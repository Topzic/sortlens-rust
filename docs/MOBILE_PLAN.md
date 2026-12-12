# Sortlens phone replacement plan

**Status: proposed; implementation not yet complete.** The owner wants the existing phone app recreated as a Rust-based Sortlens phone app, replacing the current desktop-shaped mobile shell. The target combines an Apple Photos-inspired phone experience with Sortlens culling and secure access to the user's Sortlens servers from anywhere. This is a product direction for SL-J10, not a claim that the present app already has these capabilities.

## How this doc is kept current

Each numbered "Progress" subsection below is one tick of the **continuous coder**
scheduled task — `Sortlens: phone replacement loop`. The contract reproduced
from the scheduler lives at
[`docs/scheduled_prompts/sortlens-continue-loop.md`](scheduled_prompts/sortlens-continue-loop.md)
and the live lease id is named in the **Lease note** at the bottom of
[`CHECKPOINT.md`](../CHECKPOINT.md). A tick commits and pushes its slice before re-enabling the lease when the slice
is isolated; while the tree holds other agents' uncommitted work, the tick
leaves its files uncommitted and reports why rather than staging over them (see
`CHECKPOINT.md`). On the bootstrap tick it adds this doc to git on its own so
subsequent ticks read a tracked starting point. A progress note that exists only
in the working tree is not finished.

## Evidence and limits

- The owner's screenshots show: Library (light and dark, photo count, select/filter controls, Years/Months/Days/All Photos, four-column grid), For You memory/highlight cards, Albums with folder and album rows and counts, Search with recents and keyboard, Stats, a map with photo clusters, and a full-screen swipe-review view with progress, reject/skip/undo/keep. They are visual references, not proof of underlying behavior.
- The named reference is `~/Documents/sortlens-mac-handoff-20260504-190347-main`. On 2026-11-28 macOS returned `Operation not permitted` when listing it. **Access was granted on 2026-11-29** and the folder now reads: bounded audits of the project's shape, the viewer, the swipe review, the Info sheet and the album/folder `grid.tsx` route are in this doc; the album hierarchy (the `(tabs)/albums.tsx` directory) and the Library tab's `TimelineGallery` joined them on 2026-11-29, and the search tab (`(tabs)/search.tsx`) and the For You tab (`(tabs)/for-you.tsx`) joined them the same day, the places screen (`places.tsx`) joined them with its phone page on 2026-11-29, the stats screen (`stats.tsx`) joined them the same day, and the People screen (`people.tsx`) and login (`login.tsx`) joined them on 2026-11-30, and the credential store (`ios-app/src/auth/AuthContext.tsx`) joined them on 2026-12-01; the data model, settings storage and migration path audits landed on 2026-12-02 (M0 and M10 above), and backend compatibility is audited only to the wire this build speaks (paging, thumbnails, the viewer preview, and the rate/flag/label writes), while the server-only rows wait on M8/M9. Do not claim complete parity from screenshots or from one screen's audit. Continue the audit screen by screen, writing the evidence-backed matrix here and adjusting the order below. Distinguish implemented features from mockups and unsupported flows. Never copy credentials, user data or proprietary assets into this repository. **Amended 2026-12-04:** the folder is absent at that path — a fresh probe returns `No such file or directory` (ENOENT, errno 2, exit 1), `~/Documents` lists only `.DS_Store` and `.localized`, and Spotlight finds no `sortlens-mac-handoff*`; the audits above remain the evidence base, and a tick that finds it absent records the error and makes no new parity claim.

- The named reference is `~/Documents/sortlens-mac-handoff-20260504-190347-main`. On 2026-11-28 macOS returned `Operation not permitted` when listing it. **Access was granted on 2026-11-29** and the folder now reads: bounded audits of the project's shape, the viewer, the swipe review, the Info sheet and the album/folder `grid.tsx` route are in this doc; the album hierarchy (the `(tabs)/albums.tsx` directory) and the Library tab's `TimelineGallery` joined them on 2026-11-29, and the search tab (`(tabs)/search.tsx`) and the For You tab (`(tabs)/for-you.tsx`) joined them the same day, the places screen (`places.tsx`) joined them with its phone page on 2026-11-29, the stats screen (`stats.tsx`) joined them the same day, and the People screen (`people.tsx`) and login (`login.tsx`) joined them on 2026-11-30, and the credential store (`ios-app/src/auth/AuthContext.tsx`) joined them on 2026-12-01; the data model, settings storage and migration path audits landed on 2026-12-02 (M0 and M10 above), and backend compatibility is audited only to the wire this build speaks (paging, thumbnails, the viewer preview, and the rate/flag/label writes), while the server-only rows wait on M8/M9. Do not claim complete parity from screenshots or from one screen's audit. Continue the audit screen by screen, writing the evidence-backed matrix here and adjusting the order below. Distinguish implemented features from mockups and unsupported flows. Never copy credentials, user data or proprietary assets into this repository. **Amended 2026-12-04:** the folder is gone from this Mac — `ls ~/Documents/sortlens-mac-handoff-20260504-190347-main` answers `No such file or directory` (ENOENT, not the 2026-11-28 `Operation not permitted`), `~/Documents` holds only `.DS_Store` and `.localized`, and no `sortlens*` entry remains; the audits above stand as read on their dates, the screens they did not reach stay unaudited, and re-auditing waits on the owner restoring the folder.
- `apps/sortlens-mobile/src/lib.rs` hosts the shared desktop shell over whichever catalog the chosen source opens: this phone's own library, or the paired computer's mirror under `Server/Library`. `places.rs` looks in the iOS sandbox's Documents folder, not the system Photos library. Pairing and sending live in `send.rs`; since SL-J11.4 the phone's whole shell reads either library — the mirror is synced on launch, on a switch to the computer's source and then every five minutes, the pictures come over the paired wire, and the source is chosen on first run or in Settings and switched by the chip (SL-J11.3). `crates/remote/src/client.rs` contains client helpers for snapshot and thumbnails; `apps/sortlens-server` exposes allow-listed commands, thumbnails, and uploads. What the sources still do not do is listed in the "Library sources (SL-J11)" section below.
- **Security constraint:** today's `TcpTransport` and `sortlens-server` use plain HTTP/TCP on loopback, including pairing codes and bearer tokens (a `--bind lan` start serves the pinned TLS identity unless `--allow-plaintext-lan` asks otherwise, and such a plaintext LAN link is never safe to expose); until 2026-12-01 the phone kept the token in its settings file (the iOS build now uses the Keychain, and Android's Keystore bridge is still owed — M8 below). LAN binding is not safe Internet access. Do not expose the existing server or forward its port to the Internet, or claim that it works securely from anywhere. The replacement requires authenticated encrypted transport, protected credentials and a reviewed remote-access deployment before external use. **Amended 2026-12-04 (SL-J11):** choosing the owner's computer as the phone's library source changes *which* library the shell reads, never this paragraph's terms. The Server source is the same six-digit pairing, pinned TLS identity and scoped device token already shipped; a phone that cannot verify the desktop reads its last mirror and says so, and it never falls back to a plaintext link. "From anywhere" still means the owner's own VPN or overlay, and nothing in SL-J11 exposes or forwards the plain-HTTP server.
- Xcode 27.2 with the iOS 27.2 SDK, a booted iPhone 17 simulator and a paired iPhone 15 were present on 2026-11-28; one Apple Development identity exists. The simulator launch works after the scene-lifecycle fix recorded under M1, and the window now reports the phone's safe-area insets (62 pt top, 34 pt bottom) instead of zero — the shared shell now lays out inside them (M2 progress). The frame was stretched and its bottom 96 pt cropped because the pinned winit fork's iOS `inner_size()` reported 402×778 for a 402×874 layer; that was **fixed 2026-11-28** by the vendored winit patch in `vendor/winit` (M2 progress has the measurements and the 1206×2622 screenshot), and the simulator launch now shows the whole bar. The earlier launchable bundle relied on falsified `LC_BUILD_VERSION ... sdk 18.0` metadata; that is gone. The GPU-limit clamp in `apps/sortlens-mobile/src/entry.rs` landed in `c878251`; it is part of the build that launches and is a committed change, not a working-tree one. A real-device launch was not attempted: installing over the existing device app needs a decision about bundle identity and its data (M10), and signing stays the owner's. **Amended 2026-12-04:** `xcrun xcdevice list` reports both paired iPhones `available: false`, so the device launch is still not attempted; the simulator build, link and launch are current. Toolchains and devices can change: probe before reporting a blocker. A development profile is not a distribution identity or a reproducible release pipeline.

## Product and architecture decisions

1. **Rust-first, phone-native product.** Keep the catalog/domain, culling rules, sync and protocol in testable Rust shared with desktop/Android where appropriate. Build a dedicated mobile navigation and presentation layer, not the desktop shell squeezed into a phone. Evaluate egui's real-device safe areas, navigation, gestures, accessibility, image throughput and iOS lifecycle in the first vertical slice. Use a small platform bridge/host where OS APIs demand it; if a native UIKit/SwiftUI presentation is required for fidelity and accessibility, record the boundary and rationale rather than pretending it is pure Rust. Do not start a second unrelated application or change the desktop UX to fit the phone.
2. **Sources are explicit.** Support the iOS Photos library and separately named remote Sortlens servers, each with its own authorization, identity, status and cache. Specify whether the library is combined or source-scoped after the handoff audit; never silently merge identities or imply a server is connected. Multiple servers and offline behavior must be designed explicitly, not assumed. **Amended 2026-12-04 (SL-J11):** the handoff audit is done and this is specified in "Library sources (SL-J11)" below — three modes, `Phone`, `Server` and `Both`, one active at a time, each with its own identity and cache; `Both` means both configured, not both painted, and the merged timeline is an optional late phase that is never the default.
3. **Safety.** Viewing, rating, flagging and staging a review do not silently delete originals. Destructive operations require an explicit confirmation, scope, permissions and a reversible or clearly explained outcome. Test on fixtures/copies, not the owner's photo library. Preserve catalog and signing data on upgrades; prove any migration and rollback before replacement.
4. **Appearance and access.** Match the reference's hierarchy and interactions without copying Apple's artwork. Respect safe areas, system bars, keyboard, rotation, dark/light and system appearance, dynamic type and VoiceOver; never paint beneath controls or hide data behind a floating tab bar. Network and photo/location permissions are opt-in and explain why they are needed.
5. **Connectivity.** Make a verified private-network route (for example an owner's VPN) the first remote deployment option, and design authenticated TLS plus trusted server identity for direct connections as a separate, reviewed option. Neither requires choosing a paid service now. Expiring pairing and scoped, revocable credentials must work over encrypted channels; store device secrets in the OS secure store. Define discovery, DNS, NAT, certificate trust and reconnect behavior, and do not imply a server is reachable when the Mac is asleep or offline. No unauthenticated public endpoints, hard-coded secrets or silent telemetry.

6. **Viewing is the one place the phone stops looking like the desktop (owner decision, 2026-11-29).** The owner keeps the desktop-shaped browsing shell — the same grid, controls and vocabulary make switching between phone and desktop cheap — and does not want it replaced. What is wrong is the *viewing* surface: on a phone the shell's title strip, tab bar, notice bell and the detail footer's facts, Previous/Next, keywords, suggestions and histogram all crowd around a photograph that should be the screen, where the old Sortlens phone app felt like an iOS photo viewer. So: keep the grid, Search, Albums, Settings and More as they are, and when a photo is opened on a phone paint a photo-first viewer — the picture full-bleed on a black field with every strip of the shell stood down; one tap (and the system back swipe) reveals a translucent top strip (back, position, one overflow) and a bottom strip, both fading after a few seconds; swipe pages, pinch or double-tap zooms, drag down or back dismisses. The facts, keywords, suggestions and histogram move behind the overflow into one Info sheet instead of sitting permanently under the picture, and swipe review keeps the old app's keep/reject/skip/undo row drawn translucently over the photo rather than in a footer under it. This is presentation only: the shared tokens, both themes, the safe area and one accessibility element per control still hold, and no Apple artwork is copied. The reference for gesture and chrome behavior is the old app — read it from the handoff project when access allows, and build from the owner's screenshots and this paragraph until then.

## Ordered work and acceptance gates

Each unchecked item is a real deliverable. Ship small vertical slices in dependency order; tests and an honest device result belong to each slice. Avoid checking a box based only on mock data, a compile, a screenshot or an untested design.

- [ ] **M0 — Reference audit and parity matrix.** Access the handoff project; list each real screen, entry/exit path, gestures, settings, local/remote source, data and security behavior with file paths and observed vs inferred status. Map these to Rust equivalents and explicitly list gaps, unknowns and migration implications. Include the supplied screenshots. Obtain any missing product decisions instead of inventing behavior. This audit gates claims of feature-complete replacement, but platform-foundation work below can proceed independently.
  **Progress (2026-11-29): the folder opened, and the first screens audited are the viewer and the swipe review.**
  `~/Documents/sortlens-mac-handoff-20260504-190347-main` now lists; the earlier `Operation not permitted`
  was macOS TCC and the owner granted the drive. Observed, not inferred: it is an Expo/React Native
  TypeScript project. `ios-app/app/` holds the screens — `viewer.tsx` (1,994 lines), `grid.tsx` (1,209),
  `swipe.tsx` (856), `(tabs)/index.tsx` (580), `(tabs)/albums.tsx` (766), `(tabs)/search.tsx` (473),
  `(tabs)/for-you.tsx` (527), `stats.tsx` (729), `places.tsx` (530), `people.tsx` (248), `login.tsx` (133) —
  with `ios-app/src/components/` (`Glass`, `SwiftGlass`, `PhotoInfoSheet`, `AddToAlbumModal`,
  `PhotoMetadataEditorSheets`), `ios-app/src/api/client.ts`, and `ios-app/src/utils/viewerSessions`; the
  desktop is `frontend/`, the server `backend/`, and `docs/feature-comparison.md` and
  `docs/MOBILE_TAILSCALE.md` exist. The viewer's behaviour, read from `viewer.tsx`: the photograph is
  full-screen with a pager (`Gallery`); chrome is a `chromeVisible` state toggled by a single-tap gesture
  that fails if a finger moves more than 8 pt (`useChromeTapGesture`) with a 260 ms `CHROME_TAP_DELAY`; the
  chrome is glass (`GlassCircleButton`, `GlassView`) laid out against `useSafeAreaInsets`; the top names the
  photo in relative words (`viewerChromeLabels`: `Today 3:42 PM`, `Yesterday`, a weekday, else a long date)
  plus the place; the bottom is a filmstrip of 54/40-point thumbnails and a 48-point toolbar; landscape
  shrinks capsules and filmstrip until they fit the top and bottom bands (`fitLandscapeChrome`); there is a
  `PhotoInfoSheet`, a Ken Burns slideshow and video via `expo-video`. The Info sheet's own source
  (`ios-app/src/components/PhotoInfoSheet.tsx`) is a full-screen black `ScrollView`: a date line
  (weekday • date • time), the filename without its extension, an `Adjust` date link, a camera card
  (make + model and a format pill, the lens and aperture, megapixels • dimensions • size, then
  ISO/focal/shutter stats), a map card with a photo pin and a geocoded place plus `Adjust` and
  `Add a location…`, and `Tags` with an add field and removable chips. It paints no histogram and no
  suggested keywords; those rows come from this repo's desktop footer, which the phone's sheet now also
  carries. Editing a date or a location is an HTTP `PATCH` to the handoff's backend, so that path is
  unbuilt here, and the Rust sheet prints facts the handoff card does not (kind, folder, rating, flag,
  label, status). The grid's selection semantics are audited under decision 6's (7) entry below. The
  album/folder grid route's filter and source behavior and the Library tab's `TimelineGallery` date
  sections are audited in the next two bullets; the album hierarchy is audited in the one after them, and
  search ranking, the data model, the backend protocol, settings and migration are
  still unaudited. This screen is what decision 6's viewer is
  matched against.
  - **The album/folder grid route audited (2026-11-29).** `ios-app/app/grid.tsx` is the
    folder/album/recycle-bin grid (`/grid`), separate from the Library tab. Its data is the
    handoff's server, not the phone's Photos library: `useBrowse(browseParams)` reads
    `collection_id`, `face_group_id`, `folder`, `folder_ids`, `tags_filter`, `media_type`,
    `rating_min`, `flag`, `sort`, `order`, `search`, `group_level`, `group_key` and
    `direct_only` (lines 138–170), and thumbnails travel through `AuthImage`/`viewerSessions`.
    The visible filter sheet (862–899) offers only two sorts — "Date Captured · Newest first"
    (tap again for oldest) and "Sort by Recently Added" — although those filter route params can
    arrive from elsewhere; the sheet itself cannot set rating, flag, tag, media or date range.
    Entry/exit is the back pill or chevron (733–758), and `PhotoGrid` supports pull-to-refresh,
    load-more, subfolder rows, a slideshow, share, add-to-album, a `Select`/`Cancel` run, tap and
    drag selection, and a recycle bin with restore-all/delete-all behind the overflow. Evidence is
    source reading only; no handoff build was run and no owner data or credentials were read.
    Parity matrix (handoff → Rust phone today): remote server browse → local engine only, no phone
    server browser (gap, M8); route filters and two sorts → local filter strip/sort menu, not
    remote (partial, unverified); years/months/days grouping → no phone date-section timeline
    (gap, M5); tap and drag selection plus a selection overflow → tap/held selection, the held
    drag, export and the run's own page (Favorite/Unfavorite, Add to Collection, Restore in Rejects;
    Share to the system's sheet, no Delete) (partial; (7) above); recycle-bin restore/delete-all → desktop
    receipts exist, phone parity not audited (unknown). The Library tab's timeline is audited next.
  - **The Library tab's timeline audited (2026-11-29).** `ios-app/app/(tabs)/index.tsx` (580 lines) is the
    Library tab, and its photographs are a *server's*: rows come from `useBrowse`/`api` with bearer headers
    and thumbnails from `AuthImage` at `getThumbUrl(id, 512)`, so this screen browses the handoff's backend
    rather than the device's Photos library. Its header is a native title with a subtitle (§53–66) and a
    trailing `Select`/`Cancel` beside a selection-menu button (§68–113); the body is `<ZoomBar>` (§427)
    over `<PhotoGrid>` (§439) with `emptyMessage="No photos in your library yet"`, and an
    `offlineFolderCount` banner (§423) says how many folders are away. The grid under it is
    `ios-app/src/components/TimelineGallery.tsx` (1,142 lines): one `FlashList` of month sections,
    `MONTH_HEADER_H = 36`, `GAP = 1.5`, `SCROLL_SETTLE_MS = 120`, a `SELECT_ACTIVATE_MS` of 220 ms
    outside a run and 120 ms inside it, an `EDGE_ZONE` of 88 pt whose drag-select auto-scroll ramps from
    10 to 120 px/frame over `EDGE_ACCEL_MS = 1600`, and every thumbnail asked for at 512 points so a pinch
    zoom-out reuses the cache. The data is `useTimelineLibrary`
    (`ios-app/src/hooks/useTimelineLibrary.ts`, 1,003 lines): `MONTH_PAGE_SIZE = 60` photographs per
    month page, `HOT_MONTH_CAP = 8` months held, `LOAD_BUFFER_PX = 1200` and `EVICT_BUFFER_PX = 3200`
    around the viewport, one `AbortController` per month, and up to 8 months persisted in AsyncStorage as
    `sortlens_timeline_month_<sort>_<order>_<key>` in 60-item pages. A month's body height is
    `ceil(count / columns)` rows of `rowStride`, so the list scrolls to a photograph and not only to a
    month. `ios-app/src/utils/timeline.ts` (107 lines) fixes the order the sections are cut from: capture
    time is EXIF, then mtime, then `created_at`; the position caption is `Today`, `Yesterday`,
    `Mar 4`/`Mar 4, 2025` or `Unknown`; a same-day *oldest* edge reads `Just now`/`15m ago`/`3h ago`
    rather than a second `Today`; `rowIndexAt` binary-searches row starts and `photoIndexForRow` skips
    the leading folder tiles. `ios-app/src/components/TimelineScrubber.tsx` (280 lines) is the right-edge
    track: a 36-pt thumb, `HIDE_MS = 1100`, a `1,234 / 5,678` count caption with the position date under
    it, and the two edge labels. `ios-app/src/utils/gridViewPrefs.ts` fixes the pinch's ladder at
    6/5/4/3/2 columns (`GRID_COLUMN_STEPS`), three by default, persisted under
    `sortlens_library_grid_view`; `utils/grouping.ts` names the four zoom levels
    (`years`/`months`/`days`/`all`) and gives each section a `<n> item(s)` subtitle. Evidence is
    source reading only; no handoff build was run and no owner data or credentials were read.
    Parity matrix (handoff → Rust phone today): a month-section timeline with 36-pt headers → the phone
    buckets by year, month and day under 36-point headings with the handoff's `<n> item(s)` subtitles,
    newest first and undated last, while `All` stays the flat lattice (`phone_section_grid` in
    `crates/ui/src/shell.rs`, landed 2026-11-30, the M4 progress below); a right-edge scrubber with a
    position count and a relative date → the phone's Library rides the same 2-point track, 36-point thumb
    and 22-point hit strip while the grid moves or a finger holds it, with a `1,234 / 5,678` caption over
    the `Today`/`Yesterday`/date line and the newest and oldest month at the ends, hiding 1.1 s after the
    last movement; the month is the long catalogue name rather than the handoff's `Mar 4`, and the caption
    is not bold (landed 2026-11-30, the M4 progress below); 2–6 persisted
    columns from a pinch → the phone walks the handoff's ladder (6/5/4/3/2) one step per two-finger gesture,
    committed on the release past `1.12` or under `0.88` and kept by the host in its settings file (landed
    2026-11-30, the M4 progress below); the ladder is anchored at the density's own count, so a comfortable
    402-point phone opens two across where the handoff opens three, the justified grid — the phone's default —
    reads the step as a row's target height rather than an exact count, and the live rubber-band scale is not
    painted (partial, M4); 60-photo month pages with an 8-month cap, a per-month abort and a
    month-keyed cache → the engine pages the library and the phone caches thumbnails, but nothing is keyed
    by month (partial); `Select`/`Cancel` plus drag-to-extend with edge auto-scroll → `Select`/held-finger
    runs, tap ticks and the held drag landed 2026-11-30, as did the held drag's edge auto-scroll (partial);
    pull-to-refresh → a Library grid pulled straight down from its top asks the host to re-read the
    library, with `Pull to reload`/`Release to reload` as a spoken capsule (landed 2026-12-02, the newest
    M10 progress below); load-more → the phone's `More` has `Load more photos` (partial);
    an offline-folder banner → the phone's Library paints the handoff's line above the zoom bar — an
    18-point `cloud-off` glyph beside `{n} folder(s) offline — some photos may not load`, 12/10 padding,
    an 8-point gap and a hairline border on the surface — and counts only the roots whose volume answered
    `Some(false)`; each missing cell still badges (landed 2026-12-03, the M4 progress below);
    the four zoom levels → the phone offers all four, the dated ones sectioned
    (landed 2026-11-30, the M4 progress below). Because this screen's
    source is its server, its audit says nothing about how the local library pages; that is the phone's own
    `photos_page` cursor, recorded under M3 above.
  - **The timeline's held-drag range audited (2026-11-30).** `TimelineGallery.tsx` arms one
    `Gesture.Pan()` with `maxPointers(1)` and `activateAfterLongPress(selectionMode ? 120 : 220)`
    (815–839); `beginDragSelect` records the pressed cell, the run as it stood, and whether the
    pressed cell was already in it (740–756); `applyDragAt` hit-tests the finger, ignores a move
    that stays in the same global cell, and repaints `idsInGlobalRange(anchor, hit)` from the
    baseline on every new one (652–670, 624–642). `onDragSelect` in `grid.tsx` (330–333) keeps
    `selectionMode` on only while the resulting set is non-empty. The edge scroll (672–729) runs
    at 60 fps in the 88-point top/bottom zones, from 10 to 120 px/frame over 1600 ms, and
    re-applies the range at the new viewport; the pinch gesture is exclusive with the drag.
    **Mapped here:** the drag, its in-mode hold, the add/remove baseline, the empty-run exit, the
    selection's overflow page and the 88-point edge scroll ship as `phone_drag`/
    `phone_paint_range`/`phone_drag_update`/`phone_edge_scroll` in `crates/ui/src/shell.rs`; the
    pinch ladder and the four zoom levels landed 2026-11-30, and the live rubber-band scale and the
    scrubber remain (partial, M4). Evidence is source reading only; no handoff build was run.
  - **The album hierarchy audited (2026-11-29): `albums.tsx` is a server-backed directory, and its album
    detail is the grid.** `ios-app/app/(tabs)/albums.tsx` (766 lines) is the Albums tab. Its data is the
    handoff server: `load()` awaits `api.listCollections()`, `api.listFolders()`, `api.listTags({limit: 40})`
    and `api.listPhoneAlbums()` — the last caught to `{configured: false}` when the Mac has no iPhone-album
    folder — plus `getAutoUploadMode()` and `getAutoUploadAlbumId()` from device storage; a failure paints
    its message and pull-to-refresh re-runs `load()`. The header is a 28 pt `Albums` title over
    `albumSubtitle` ("1 Folder · 1 Collection", pluralised, `·` only when collections exist), with the
    ellipsis as its only control. **Folders:** `sortedFolders` puts `is_favorite` first, then `label || path`
    case-insensitive; a row titles `label || path's last segment`, subtitles `"{count} items · {path}"`,
    badges `Offline` when `is_accessible === false` and greys its tint, and opens `/grid` with
    `folder_ids`, `count`, `title` and `back_title: 'Albums'`; empty reads `No folders yet`. **Collections:**
    server order, `"{count} items"`, opening `/grid` with `collection_id`. **People & Places:** `People`
    ("Review face groups and add names") pushes `/people`; `Places` ("Photos with GPS") pushes `/places`.
    **Media Types:** `Photos` (`image`), `RAW` (`raw`) and `Videos` (`video`) open `/grid` with `media_type`.
    **Utilities:** `Stats` (`/stats`), `Swipe` (`/swipe`), `Favorites` (`rating_min: 1`), `Recents`
    (`sort: exif_date`, `order: desc`), `Picks` (`flag: pick`) and `Recycling Bin` (`flag: reject`).
    **Keywords:** one chip per tag from the first 40, with `usage_count`, opening `/grid` with
    `tags_filter`; empty reads `No tags yet`. There is no `album/[id]` route: every album row is the
    already-audited `grid.tsx`, so the album detail is the grid scoped by `folder_ids`/`collection_id`.
    The ellipsis opens `AlbumsOverflowMenu.tsx`: Create Album, Create Collection, Upload Photos, then
    `Auto Upload` (Off / Upload and Keep / Upload and Remove) as checkmarked rows. Creating an album first
    asks the Mac (`listPhoneAlbums().configured`) and otherwise explains where to add the folder; naming
    is iOS `Alert.prompt` (`promptName`); `createPhoneAlbum` creates a **folder on the Mac**, not a
    collection. Uploads use PHPicker (50 at a time) into a chosen folder, optionally deleting the originals;
    auto-upload persists a mode and album and registers a background task. **Mapped here:** the phone's
    `Albums` page (`phone_albums_page`, reached from `More`) carries the local half — Folders and
    Collections, counts, favourites first and the grid scope each row opens — because those are what the
    shared engine holds; it honours a collection's saved sort/search. **The `Keywords` section, read from
    its own source on 2026-11-29:** its tags are `api.listTags({ limit: 40 })` chipped in server order
    inside `styles.chips` — a wrapped row eight points apart (751–757) — where each chip is
    `styles.chip` (758–765): a hairline-bordered capsule with a sixteen-point radius, twelve points of
    side padding and seven above and below, holding the name at 13 points and `usage_count` at 11 in the
    secondary colour six points after it. A chip's tap is an `openBrowse` carrying the tag as its title and
    its `tags_filter`, and `tags.length === 0` paints a plain `No tags yet` instead of the chips
    (622–644). **The `Media Types` section, read from its own source on 2026-11-30:** at
    `(tabs)/albums.tsx` 559–579 the section is a `SectionHeader title="Media Types"` over three `Row`s
    with no counts and no request of their own: `Photos` (subtitle `All still images`, tint `#007AFF`,
    glyph `images`) calls `openBrowse({ title: 'Photos', media_type: 'image' })`; `RAW`
    (`Camera RAW files`, `#FF9500`, `film`) calls it with `'raw'`; `Videos` (no subtitle, `#AF52DE`,
    `videocam`) calls it with `'video'`. Each `openBrowse` is the already-audited `/grid` route with
    `media_type` as its only browse parameter, so the section opens the server's grid, not a screen of
    its own. **Gaps,
    explicit:** the `People & Places` section paints its `Places` row only (2026-12-03) and no `People`
    row, because the handoff's face groups are its server's data and this engine has none; only the
    create/upload/auto-upload menu's local half (its
    `Collections` header `+ New Collection…` row landed 2026-12-03 over `Engine::create_collection`,
    while `New Album`, `Upload` and `Auto-upload` are server-only and wait on M8); local roots
    and collections rather than the server's `RegisteredFolder`/`Collection`; every section reads the
    local catalog because the phone's server client is M8 work. The `Utilities` rows, the keyword chips
    and the media-type rows are ported over the local catalog's own questions, vocabulary and kinds (M5
    progress below), and that page's evolution is tracked under M5 too.
  - **The search tab audited (2026-11-29): `search.tsx` searches the Mac's library, and its Recents
    page is a page of its own.** `ios-app/app/(tabs)/search.tsx` (473 lines) takes its chrome from
    `src/search/SearchChromeContext.tsx`: `query` is what the field holds, `submitted` is what the grid
    shows, `runSearch` trims a value into both, and `clearSearch` empties both and asks the registered
    runner for `''`. With nothing submitted the screen is the idle page: a `Recents` heading with a
    `Clear` pill only when the list is non-empty (and a decorative chevron beside it), the typed query
    as a `Search for “{query}”` row that runs it on tap, `Searches you run will appear here` when the
    list is empty, and a horizontal strip of square `CARD_SIZE` cards; each card runs another
    `api.searchImages(query, 1, 1, …)` just to paint one thumbnail and labels itself in curly quotes.
    Once submitted, `useBrowse({ search: submitted, semantic_query: … })` pages the **server's**
    library through `PhotoGrid`: a chevron-back `Recents` row calls `clearSearch`, and the grid's
    header reads its `error` string or `{total.toLocaleString()} results for “{submitted}”`; loading,
    loadingMore, refresh and the `No matching photos` empty message are the grid's own. Recents are
    `src/utils/recentSearches.ts`: the `sortlens_recent_searches` key in AsyncStorage, `MAX_RECENT`
    12, `addRecentSearch` trimming, moving a case-insensitive repeat to the front and cutting at 12,
    `clearRecentSearches` removing the key. Semantic search appears only when
    `aiFeatureStatus.semantic_enabled && clip_model_ready`, with a status line explaining text, tag
    and visual matching and how many photos have vectors. **Mapped here:** the phone's Search screen
    (`phone_search` in `crates/ui/src/shell.rs`) now paints the same idle structure — `Recents`, the
    `Clear` pill only when rows exist, the empty sentence, remembered queries that run on tap — and
    the submitted state's `{n} results for “{q}”` line over the existing results grid and no-match
    card. Its list is `UiState::recent_searches` (trimmed, case-insensitive de-duplicated, 12) kept in
    the phone's `config.toml` (`prefs::Search`, `remember_searches`) because a phone here has no
    AsyncStorage. **Gaps, explicit:** cards are text rows rather than thumbnails (the handoff spends
    one search per card on a picture); there is no semantic/visual search or vector-coverage line,
    because the phone's library is local and the semantic index is the Mac's; results are the
    phone's live-filtered grid, not a server page, so there is no paging spinner or pull-to-refresh
    inside search (paging is the top bar's `Load more photos`, which imports more of the library);
    the field filters as it is typed, which is this app's deliberate phone-first choice, so the
    handoff's separate `Search for “…”` row and its chevron strip have nothing to do; and the
    handoff's error string is the shell's engine notice instead. **Corrected 2026-12-02:** this bullet
first described only the results and left out what the server *matches*. `browse.py` (577–594) answers
`search` with `i.filename LIKE ?` OR `EXISTS (… LOWER(t_s.name) LIKE LOWER(?) …)` — the file name or a tag
name — while `Filter::text` here matched the name and path alone, so the phone's box could not find a tagged
photograph by its word; `crates/catalog/src/query.rs` now folds the tag list into the same substring test
(M5 progress below). Still unbuilt from this screen: the semantic/CLIP half, the server's page-by-page results
and the per-card thumbnail search. The page's evolution is under M5
    below.
  - **The For You tab audited (2026-11-29): `for-you.tsx` is a server-backed card feed, and its two
    sections are the Mac's tags and faces.** `ios-app/app/(tabs)/for-you.tsx` (527 lines) loads
    `api.getMemories()`, `api.listTags({ limit: 80 })` and `api.listFaceGroups()` together (179–186);
    a failed face call only raises an error line, and `tagged_moment` memories are dropped so a
    low-count tag card cannot appear twice (187–191). `featuredPeople` is every face group with at
    least `MIN_PERSON_PHOTOS` (10) photos, most photos first then by label, cut at `TOP_PEOPLE` (6)
    (98–108); tag albums are every tag used on at least `MIN_TAG_USAGE` (20) photos, sorted the same
    way and cut at `TOP_TAG_ALBUMS` (8) (195–198). Each tag cover costs its own `api.browseImages`
    page: a random page of a 40-photo pool (`COVER_CANDIDATE_POOL`), `exif_date`, a random
    direction, then `pickDistinctCovers` keeps the cards' covers different (200–223). The feed is
    `on_this_day` memories, then `places` memories, then everything else — the other memories and
    the tag albums — shuffled (110–136). The header is a 28-pt `For You` over a 13-pt subtitle that
    joins `1 Album`/`{n} Albums`, `1 Person`/`{n} People` and `1 Memory`/`{n} Memories` with
    ` · ` and falls back to `Personal picks` (138–154); the list pads 16, gaps 16 and insets 120 at
    the bottom, and its `refreshControl` re-runs the load (336–358). People is a horizontal 96-pt
    round-tile row behind a `See All` → `/people` link, each a `{name}, {count} photos` button
    (282–330). Every card is `CARD_WIDTH` (the screen less 32) wide, radius 14, `overflow: hidden`,
    a 0.55-aspect cover and a 14-padded body with a 20/700 title and a 14 subtitle (502–527); a
    missing cover is the border colour with a 36-pt `pricetag` glyph, or a flat rect for a memory. A
    tag card opens `/grid` with its `tags_filter`; a memory card starts a viewer session over
    `image_ids` and opens the first (260–270, 397–430). Empty means no feed items *and* no featured
    people: one centred sentence naming the 20-photo floor, people and memories (334, 359–368).
    **Mapped here:** the phone's For You (`phone_for_you` in `crates/ui/src/shell.rs`) is now a card
    feed carrying the reference's floors, words and order where the local engine can answer them:
    `engine.tag_vocabulary()` supplies the keyword albums (`{n} photos`), `engine.memories(None)`
 the cards. A tag card opens the grid scoped to its keyword; a memory card opens the grid on the
 memory's own set, titled with its name (corrected 2026-12-03, the progress entry below).
 **Gaps, explicit:** there is no People section, because the audit's own finding is that
 `listFaceGroups` is the server's face clustering and this engine has none, so the subtitle
 counts albums and memories only and the empty sentence drops the handoff's "named people"; a tag
 album's cover is the keyword's first photograph rather than a random page of a 40-photo pool,
 because every cover there costs its own catalogue query and the phone decides per frame; the feed
 is not shuffled (memories in the crate's order, then albums by use), so a screenshot and a test
 can name what comes next; the count line is the shell's own `{n} photos` rather than the handoff
 `N Items`; and a memory has no pushed route of its own, so the way out is the bar or the
 `All Photos` chip where the reference pops back to the feed. Until 2026-12-03 a memory card
 opened only its cover photograph in the phone's viewer, the deviation that entry closed.

  - **The places screen audited (2026-11-29): `places.tsx` is a server map whose clustering is
    screen-space, not geographic.** `ios-app/app/places.tsx` (530 lines) is a full-screen
    `react-native-maps` `MapView` over `api.getMapImages({ collection_id, folder_ids })` (184–186), so
    its scope is the collection or folder it was opened with, and it is a route of its own rather than
    a tab. Loading is a centred `ActivityIndicator`, a failed load prints the error's own
    message, and a library with no locations reads `No geotagged photos yet` over a tinted `Close`
    that calls `router.back()` (315–335). The initial region is the payload's bounding box with its
    span ×1.35 and floored at 0.08° per axis, and a photo opened from its Info sheet starts on that
    photo at 0.06° (203–226); the top-left is a 40-pt `GlassCircleButton` close, the top-right a
    two-button glass stack — map style and locate — whose menu is `Map`, `Satellite`, `Hybrid` with a
    checkmark on the current one (347–430). From Info the screen also offers `Hide Nearby Photos` /
    `Show Nearby Photos` (400–420). A marker is a cover thumbnail and a count: 54 pt for one
    photograph, 62 pt for a cluster, a `99+` badge above that, anchored bottom-centre, with
    `tracksViewChanges` switched off after 1,200 ms because custom markers left frozen make the map
    unresponsive (38–66); the cover is an `AuthImage` with the auth headers, so a pin is the server's
    own thumbnail.
    **The clustering is the map's, so it moves with the viewport.** `src/utils/mapClustering.ts` (127
    lines) is the whole of it: `CLUSTER_PX` 75, `MAX_MARKERS` 80, `MAX_CLUSTER_INPUT` 600.
    `clusterMapImages(images, region, size)` projects each image into the viewport with that region's
    deltas — so clustering happens in points at the current zoom — buckets by
    `Math.max(16, radiusPx)` square cells, averages each bucket's latitudes and longitudes into its
    centre, sorts by count and cuts at 80, keying each cluster by its first image's id and its
    count. `prepareMapImages` keeps only the images inside the region plus a 15 % pad on every edge,
    and when that subset exceeds 600 it samples every `ceil(n / 600)`-th image instead of clustering
    all of them. `places.tsx` debounces a region change by 180 ms before it reclusters (271–282), so
    panning is cheap and the pins follow the map. A one-photo cluster is not a sheet:
    `onClusterPress` opens the viewer session over that id. A larger one sets `selectedCluster`, and
    its `ClusterSheet` is a page-sheet `Modal` titled `{n} Item`/`{n} Items` over
    `{lat.toFixed(4)}, {lng.toFixed(4)}`, with a close glyph and a three-column wrapped grid (`gap`
    6, tile `(width - 32 - 12) / 3`, radius 10) of `AuthImage` tiles, each opening the viewer at the
    tapped index (95–160, 287–299).
    **Mapped here:** the phone's Places page is `phone_places_page` in `crates/ui/src/shell.rs`, a
    `dialog_page` reached from `More`'s `Places` row. Every route to `View::Places` lands on it while
    the window is narrow — `activate_view` diverts, and a window that narrows with the map up adopts
    the page — so the desktop map is never squeezed onto a phone. It groups with
    `engine.places(PHONE_PLACES_ZOOM)`, the engine's densest-first clusters, at a fixed zoom 9
    (~0.18° cells) rather than in screen space, because a 402-point page has no viewport to cluster
    against. A row's title is the library gazetteer's name when `places.txt` names the point within
    30 km (`places::place_label`) and `places::coordinate_label` otherwise (`50.82N 0.14W`; the same
    words the desktop's selection notice uses, extracted this tick so they cannot drift), and its
    count is `{n} photo`/`{n} photos`. A tap opens the place: under a named row the coordinate, then
    a three-column, 6-gap, square grid of the cluster's photographs, each a labelled button whose tap
    selects that id and opens the viewer. Back (Escape or the host's) collapses the open place before
    it closes the page. The empty state reuses the map's `No photo has a location yet` and its EXIF
    sentence rather than inventing the handoff's wording. **Gaps, explicit:** there is no map canvas,
    tile fetch, panning, pinch, style menu, locate control, consent or attribution, because the map
    is what this page replaces on a phone and its data is the handoff's server; a place is read as a
    row rather than seen as a cover pin; the grouping is geographic and fixed rather than
    viewport-relative, so the same library always makes the same rows; the scope is the phone's
    whole local library, not the collection or folder the handoff opened the map from; the 600-image
    sample and the 80-marker cap are absent because the page groups once and scrolls; and the
    handoff's `{first}-{count}` cluster id is not needed where the centre is the key. Nothing on this
    path talks to a server, so M8's transport is not involved.
  - **The Stats screen audited (2026-11-29): `stats.tsx` is a server dashboard, and its review figures
    come from the Mac's decisions table.** `ios-app/app/stats.tsx` (729 lines) has no local data path:
    `api.getStatsInsights()` (`ios-app/src/api/client.ts` 585–586) is `GET /api/stats/insights`, and
    `StatsInsightsResponse` (`shared/api-types/index.ts` 160–208) carries `summary`, `highlights`,
    `by_year`, `by_month`, `by_month_of_year`, `by_weekday`, `cameras`, `formats`, `media`,
    `top_tags` and `geo`. The body is a `ScrollView` with a `RefreshControl`, a red error line above
    the sections when a refresh fails, and a centred spinner when the first load has no data.
    `Overview` is a two-column chip grid: Library (`summary.total_images`), Storage
    (`summary.total_size` through `formatBytes`), Videos (`media.videos`), With GPS
    (`geo.with_gps / (with_gps + without_gps)`, rounded), Folders (`summary.folders_count`),
    Collections (`collections_count`), Picks (`flagged_pick_count`) and Rejects
    (`flagged_reject_count`), plus Space Freed when `space_freed > 0` (309–351). `Highlights` tiles
    peak year, busiest month, busiest day and top weekday from the server's `highlights` record
    (353–392). `Review Progress` is the reviewed percentage of `total_images` over a green/red/yellow
    bar weighted by `total_kept + total_favorited`, `total_rejected` and `total_skipped`, with a
    kept/rejected/skipped legend and kept/rejected/favorited/rated mini stats; no reviewed decisions
    reads `Start swiping to build review stats.` (394–454). Then `Seasonality` is `by_month_of_year`
    as twelve bars captioned `All-time photos by month of year` (456–467), `Day of Week` is
    `by_weekday` captioned with the peak weekday (469–481), `Cameras` and `Top Keywords` are rank
    lists capped at 10 behind a `Show All` toggle (483–501 and 545–563), and `Formats` is a rank
    list with each format's size over a Photos/Videos count-and-bytes split (503–543). The summary is built in
    `backend/app/api/actions.py` 660–708 from decisions, `audit_log`, images, collections and
    folders: `total_reviewed = decisions + applied rejects`, `total_rejected = pending + applied
    rejects`, and `space_freed` sums `audit_log` sizes; 711–787 computes `by_year` (2000–2100),
    `by_month` (last 24), `by_month_of_year` and `by_weekday`.
    **Mapped here:** the phone's Stats page is `phone_stats_page` in `crates/ui/src/shell.rs`, a
    `dialog_page` for `UiState::phone_stats`. Every route to `View::Insights` lands on it while the
    window is narrow — `activate_view` diverts `More`'s `Insights` row, the palette and keys, and a
    window that narrows with the desktop Insights view up adopts the page on its first narrow frame —
    so the desktop's three columns are never squeezed onto 402 points. The page is one scrolling column
    of `SectionLabel`-over-`SectionCard` sections: `Overview` repeats the reference's chips from
    `engine.insights()` (library, `format_bytes` storage, videos, GPS share, folders, collections,
    picks, rejects) plus `Missing`; `Highlights` reuses the desktop strip's busiest month, busiest day,
    most-used camera and no-capture-date facts; `Months` is the same twelve-column chart and busiest
    sentence as the desktop; `Cameras` and `Keywords` are bar rows with the unnamed-camera remainder;
    and `Ratings`, `Labels` and `Kinds` carry the desktop dashboard's own distributions because the
    phone already has that data. A background recount, when one runs, paints the shared
    `Counting — n of m` line. **Gaps, explicit:** no review-progress card (the decisions table is the
    Mac's), no Space Freed, no peak-year or weekday highlight and no weekday distribution (the insights
    crate counts months and days, not weekdays), no per-format rank list or Photos/Videos byte split
    (the engine knows image/raw/video kinds, not format sizes), no top-10 cap with `Show All` (the
    page lists every row once and scrolls), and no pull-to-refresh (the page re-reads
    `engine.insights()` each frame and shows the pass's progress). This is all local catalog data: no
    token, HTTP request or server auth is involved.
  - **The swipe review screen audited (2026-11-29):** `ios-app/app/swipe.tsx` is the handoff's review
    surface, and it is full-screen black. Its top row is three glass controls: a chevron-down back at the
    left, a progress pill reading
    `Math.min(cursor_position + (current ? 1 : 0), total_images) of total_images`, and an undo circle at
    the right, all below the top safe inset.
    The photograph sits in a stage card `SCREEN_WIDTH - 24` by `0.62 * SCREEN_HEIGHT` with a dimmed next
    card behind it (the stage is *not* full-bleed; decision 6 deliberately makes this repo's phone
    full-bleed), the filename is centred at `bottom: 118`, and the bottom `GlassView` is a row of four
    56×48 pressables with 8 pt gaps in this order: Reject (`close`, `#FF3B30`), Skip (`arrow-down`,
    `#FF9500`), Undo (`arrow-undo`, white), Keep (`checkmark`, `#34C759`). The decisions are
    `SessionDecision = keep | reject | skip | favorite`; `recordDecision` runs on every tap or swipe,
    a reject additionally calls `setFlag(id, 'reject')`, and `undoDecision` restores the image and
    cursor, clearing that flag when the undone decision was a reject. The pan is left = reject,
    right = keep, down = skip, with `SWIPE_THRESHOLD`; the shared type also allows `favorite`, but this
    screen never records it. The screen has no filmstrip, Info sheet, or session overflow of its own.
    Slice 4 keeps the order,
    the fingertip targets, the glass row and undo-returns-to-the-photo, but stages decisions instead of
    writing them, drops the immediate favorite/rating and video paths, and adds the desktop session
    actions behind `More`; the old app's queue source (`startSession` over one folder) and rating stars
    are not built here. This is what the row is matched against.
  - **The People screen audited (2026-11-30): `people.tsx` is a server face-group list, and this engine has no faces.**
    `ios-app/app/people.tsx` (248 lines) is reached from the album tab's `People & Places` section
    (`(tabs)/albums.tsx` 543–550: a `People` row, "Review face groups and add names"); the `Places`
    sibling there is already the phone's rows page (M5 above). Its data has no local path:
    `api.listFaceGroups()` (`ios-app/src/api/client.ts` 417–419) is `GET /api/ai/faces/groups`, and
    renaming is `PATCH /api/ai/faces/groups/{id}` with `{label}` (421–426). A row is a 76×76
    `AuthImage` cover asked for at `thumbSize=256` (or a person placeholder), the label or
    `Unnamed Group`, `image_count ?? face_count` with `photo`/`photos` and
    `· {face_count} faces` when the two differ, `Review photos`, a chevron, and a second
    40×44-point button (plus 8-point hit slop) named `Edit name for …` that opens `Alert.prompt`
    (iOS only; Android's tap does nothing). The group's spoken name is
    `Review {name}, {face_count} detected faces`, and it opens `/grid` with `face_group_id`, the
    title and `count`. The header is a two-sentence intro ("Review photos grouped by visual
    similarity. Names are optional…"), the list has pull-to-refresh, and the
    empty state is `No face groups yet` with the Mac's enable-and-copy instructions, or
    `People unavailable` plus `Try again` on error. There is no pagination and no local detection.
    **Gaps, explicit:** `crates/engine` and `crates/core` hold no faces, face groups, detections or
    labels (grep: zero), and the phone has no server client; so the album page's `People` row and this
    screen stay unbuilt until M8 supplies the authenticated read and M9 the label write. The phone's
    `Places` page answers the other row from local GPS (M5 above); it is not a face substitute.
  - **The login screen audited (2026-11-30): `login.tsx` is a Tailscale-era username/password gate, not this app's pairing.**
    `ios-app/app/login.tsx` (133 lines) collects `Server URL`, `Username` and `Password`
    (`secureTextEntry`), signing in through `api.login` → `POST /api/auth/login`
    (`ios-app/src/api/client.ts` 205–210), then replacing the route with `/(tabs)`.
    `ios-app/src/auth/AuthContext.tsx` 91–115 trims a trailing slash, stores the returned bearer token
    and base URL in `expo-secure-store` (`sortlens_auth_token`), and installs an `onUnauthorized` that
    deletes the token; `DEFAULT_SERVER_URL` is the empty string and the subtitle says
    "Browse your photo library over Tailscale", so the handoff assumes a private tailnet rather than a
    public endpoint. **Gaps, explicit:** the phone's Send to desktop pairs by a six-digit code over
    plaintext TCP and keeps its token in `config.toml`; it has no username/password login, no secure
    store, no certificate or server identity and no revocation. Painting this form before M8 would put
    a login over the unsafe transport the plan forbids exposing. Build it as M8's authenticated,
    encrypted client with OS-protected credentials; the layout can then follow this screen, but the
    security decisions are not the handoff's.
  - **The credential store audited (2026-12-01): the reference keeps its session token in the OS secure store, and the phone now does too.**
    `ios-app/src/auth/AuthContext.tsx` 11–12 names `TOKEN_KEY = 'sortlens_auth_token'` and
    `BASE_URL_KEY = 'sortlens_base_url'`; 47–58 reads both through `expo-secure-store` on launch;
    102–103 writes the token and the URL after `api.login`; 38–41 and 121 delete the token in the
    401 handler and on logout. `expo-secure-store` is the iOS Keychain and, on Android, its
    Keystore-backed store, so the reference never leaves a bearer token in AsyncStorage or a settings
    file. **Mapped here:** `apps/sortlens-mobile/src/secret.rs` is that store — a `Vault` whose iOS
    implementation is a Keychain bridge in `apps/sortlens-mobile/ios/main.m`
    (`kSecClassGenericPassword`, service `app.sortlens.mobile`,
    `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`) with a 0600 fallback file for a host whose
    bridge has not landed; `secret::adopt` moves a token the old build wrote into `config.toml`
    and clears it (the M8 progress below). **Gaps, explicit:** Android still has no Keystore bridge, so
    its token sits in the fallback file inside the app sandbox (the same protection as before this
    slice, not better); the handoff's `BASE_URL_KEY` has no separate protected copy here because the
    address is not a secret; biometric access control and Keychain access groups are not used by either
    app. The audit's remaining unread surface is the handoff's own `docs/feature-comparison.md`
    claim-by-claim check (M10), not the data model.
  - **The data model, settings and settings storage audited (2026-12-02), and the first gap it named is closed.**
    Read, not inferred: `backend/app/core/database.py` holds `images` (`star_rating`, `color_label`,
    `flag DEFAULT 'unflagged'`, `mtime_ns`, `sha1_quick`, `media_type`, `duration…`), `folders` (`label`,
    `is_favorite`, `color`, `sort_order`), `collections` (`is_smart`, `smart_rules`, `is_favorite`, `color`),
    `collection_members` (`source`), `sessions` (`folder_path`, `sort_mode`, `filter_settings`,
    `cursor_position`), `decisions` (`decision`, `applied_at`), `quality_scores`, `duplicate_groups`,
    `audit_log`, `settings`, `tags`/`image_tags`/`collection_tags`, and migrates with `PRAGMA` checks.
    `backend/app/api/images.py` accepts `_VALID_LABELS = {red, yellow, green, blue, purple, None}` and
    `_VALID_FLAGS = {pick, reject, unflagged}`; a single `PUT` is an idempotent field write that answers the
    stored value (404 for an unknown image, 422 for a bad value), and a batch answers `updated = len(ids)` —
    the number *requested*, not the number changed. `backend/app/api/tags.py` keeps tags `COLLATE NOCASE` and
    calls a second removal of the same tag a 404. `backend/app/api/actions.py` counts
    `total_reviewed = decisions + applied_rejected`, `total_skipped = decisions WHERE decision='skip'` and
    `total_favorited` from the `audit_log`. `backend/app/api/browse.py` filters on
    `pattern="^(pick|reject|unflagged)$"` and reads `COALESCE(i.flag,'unflagged')`.
    `backend/app/api/settings_api.py` is a server-side key/value table with
    `_ALLOWED_DELETION_MODES = {trash, rejected_folder, permanent}` and `_ALLOWED_THEMES = {system, dark,
    light}`. **Mapped here:** `Flag`'s `none` is the handoff's `unflagged` (one value, one word per build),
    and this catalogue has no `decisions` journal, so a frame a person skips is indistinguishable from one
    nobody has looked at (the gap the phone's stats page records). Our single-row writes answer a
    *changed* count rather than echoing the value, which is stricter: a write that changes nothing is
    reported as such instead of as a success. **Gaps, explicit:** the phone has no duplicate groups,
    quality scores or smart collections (not in the reference's phone screens either); its settings are
    local (the handoff's `settings` rows are the desktop's), and there is no migration of the handoff's
    SQLite library into this catalogue — M10 owns that decision. **Closed this tick:** the reference also
    kept each answered browse page on the phone itself (`ios-app/src/hooks/useBrowse.ts`: 180 rows, eight
    questions, `sortlens_browse_snapshot_v2_` + an FNV hash of the pruned parameters, with folder, path,
    GPS, camera facts and keywords blanked by `sanitizeForOffline`), and this build kept its page only in
    memory. `apps/sortlens-mobile/src/page_cache.rs` now writes the page the desktop answered to
    `Cache/remote-page.json` beside the library, bounded to 180 rows, keyed by the address, port, filter
    and order, and `DesktopLink` paints it under the existing refusal sentence when a launch cannot reach
    that same desktop.
  - **The reference folder is gone from this Mac (2026-12-04, M0 evidence).** A loop that probed before
    reporting a blocker found `~/Documents/sortlens-mac-handoff-20260504-190347-main` absent: `ls` answered
    `No such file or directory` (ENOENT, not the 2026-11-28 `Operation not permitted`: the folder read
    on 2026-11-29 is gone, not denied). `~/Documents` holds only `.DS_Store` and
    `.localized`, and no `sortlens*` entry remains there. Everything audited above stands as read on its
    date; the screens those audits did not reach stay unaudited, and this matrix does not infer them from
    screenshots. Re-auditing waits on the owner restoring the folder.
- [ ] **M1 — Reproducible iOS host and device baseline.** Provide a maintained, documented build/install/run path for both Apple Silicon simulator and real device using Xcode and Rust. Resolve the current UIKit scene-lifecycle incompatibility properly (not by falsifying SDK metadata), configure bundle metadata and Photos/local-network usage descriptions, and handle GPU capability differences. Establish safe-area, lifecycle, foreground/background and error reporting. Keep signing identities and profiles out of the repo. Tests: compile/link both targets; simulator launch and a real-device launch, with build/OS/version and observed result recorded. No desktop or Android regression. Identify which signing/distribution steps still need the owner.
  **Progress (2026-11-28): the scene-lifecycle incompatibility is fixed honestly, and the simulator path is one command.** `apps/sortlens-mobile/ios/main.m` adopts scenes: the bundle's manifest (generated by `cargo xtask ios`) names a `UIWindowSceneDelegate`, and a bridge on `-[UIWindow initWithFrame:]` assigns the foreground `UIWindowScene` to winit 0.30's scene-less window, because iOS 26+ never displays a window without one. This is not the old SDK-metadata falsification: the app is linked against SDK 27.2 and stamps 27.2. `cargo xtask ios sim` builds the release static library for the simulator's architecture, writes `Info.plist` (scene manifest, Photos and local-network usage descriptions, orientations, launch screen; bundle id `app.sortlens.mobile`), compiles the host, links it against the SDK `xcrun` reports with no `platform_version` override, installs and launches on the booted simulator. `cargo xtask ios device` builds and links the `aarch64-apple-ios` bundle and stops, leaving signing to the owner. Verified: the app launches where the un-adopted build trapped in `___UIApplicationEvaluateRuntimeIssueForNoSceneLifecycleAdoption`; the installed bundle's log names `app.sortlens.mobile-default` as its scene and realizes the scene's safe-area settings, a prototype of the same bridge measured insets 62/34 where the scene-less window reported 0/0, and the screenshot shows the same shell rendering as before, still under the status bar until M2 applies the insets. The build sets `IPHONEOS_DEPLOYMENT_TARGET=15.0` so cc-rs's C objects (ring, sqlite, tract) no longer carry the SDK's 27.2 stamp; the link is warning-free and the executable stamps `minos 15.0, sdk 27.2`. `cargo test -p sortlens-mobile` passes. Tests in `xtask/src/ios.rs` hold the plist keys and usage strings, the link using the given SDK with no faked platform version, every framework and system library, and both targets. The simulator target `aarch64-apple-ios-sim` must be installed in the project toolc... (line truncated to 2000 chars)
  - **A launch that died now says why, and the simulator command reads it back (2026-11-29, M1 progress).**
    Rust's `eprintln!` is not a place a phone can show, so a build that quit before its first frame left a
    black screen and no reason; that is how the earlier scene and GPU-limit defects had to be found.
    `apps/sortlens-mobile/src/launch.rs` keeps one capped (8 KiB), atomically replaced `launch-report.log`
    under the app's private directory: `launch` before `crate::run`, `run` with eframe's error when it
    returns, and `panic` from a hook that records before the default hook still prints. Lines carry
    microseconds, so a relaunch in the same second cannot inherit the failure it replaced. `cargo xtask
    ios sim` now takes the data container from `simctl get_app_container`, waits up to ten seconds for a
    line from this launch, lets a newer failure win after a 1.2 s settle, and fails with the app's own
    words; no report is a launch that died before Rust. Tests: newest-entry ordering, an older failure
    not counting against a later launch, a damaged line never becoming a failure, the 8 KiB cap, a panic
    staying one line, the entry point's hook → launch → run → failure order, and the command reading the
    file and directory the mobile crate writes. Verified on the booted iPhone 17 simulator (iOS 27.0,
    Xcode 27.2): `cargo xtask ios sim` built, linked, installed and launched `app.sortlens.mobile` (pid
    46597) and printed `launched app.sortlens.mobile; the newest report line is launch at
    1795935403860335`; the container held one tab-separated line, `1795935403860335`, `launch`, `the host
    reached Rust`, and the app stayed running. **Not verified:** the failure path end to end (its parser,
    ordering and hook are unit-tested; the GPU-limit defect that motivated the report no longer reproduces),
    and a real device.
  - **A resume is in the report, not just in the frame (2026-11-29, M1 progress).**
    The launch report knew `launch`, `run` and `panic`, so an app that came back to the front after
    Files or another app looked exactly like one that had never left. `apps/sortlens-mobile/src/launch.rs`
    adds the `foreground` and `background` events and `record_scene`, keeping the one capped (8 KiB),
    atomically replaced file; `entry.rs` keeps the directory the host chose and exposes
    `sortlens_mobile_scene_foreground`/`_background`; `ios/main.m` reports the generation it just counted
    from `sceneDidBecomeActive` and the last one it answered from `sceneDidEnterBackground`. The number in
    the report is the same one `activation::Generation` gives the app, so a resume's report line and the
    frame it causes share a generation. A scene event before the directory is chosen is dropped rather than
    guessed, and a failed write still never fails a launch. Tests:
    `a_return_to_the_front_and_a_departure_are_report_lines_with_their_count` (both events, their count,
    neither a failure, one line per transition), `a_return_to_the_front_and_a_departure_reach_the_launch_report`
    (the two Rust calls follow the count inside the delegate methods, and the directory is remembered before
    the event loop), and `a_failure_after_this_launch_is_the_one_the_command_reports` (a scene line is not a
    failure; the reader knows both words). Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2):
    `cargo xtask ios sim` built, installed and launched pid 57018 and printed `the newest report line is
    foreground`; opening Settings and returning then wrote `background  left the front at activation 1`
    followed by `foreground  activation 2` after the launch's own `foreground  activation 1`. **Not verified:**
    a real device (the paired iPhone 15 is `unavailable`), and a departure iOS skips when it ends the process
    directly rather than backgrounding it.
  - **The keyboard is a host inset, so the shell ends above it (2026-12-04, M1 host progress; M2's keyboard gate
    consumes it).** The gap was observed on the simulator, not inferred: the Search screen raised the iOS keyboard
    over the whole bottom bar and the end of the results, and `apps/sortlens-mobile` had no keyboard path at all — the
    only insets came from `safeAreaInsets`, which UIKit does not grow for the keyboard. `ios/main.m` now observes
    `UIKeyboardWillChangeFrameNotification` once per process on the window the app draws into, converts the end frame
    into that window's coordinates, and reports only the overlap with its bottom edge (zero for a floating iPad
    keyboard that does not reach it, a missing frame, or no window). The height reaches Rust through
    `sortlens_mobile_keyboard_inset` (`entry.rs`); the new `src/keyboard.rs` stores it as an atomic `f32`, treats a
    negative, infinite or NaN height as down, and wakes the remembered egui context only when the height changed.
    `lib.rs` folds it into the safe area with `layout_insets`: the larger of the home indicator's 34 points and the
    keyboard's height wins, because the keyboard already covers the home indicator; the shell's child `Ui` and
    `UiState::safe_bottom` use that layout, while `safe_bands` still paints only the real safe area. With no keyboard
    (desktop, Android, hardware keyboard) the bottom inset is unchanged. Red first: with `layout_insets` returning its
    argument, `the_keyboard_lifts_the_shell_above_its_top_edge` failed at `left: 34.0, right: 336.0`; it passes now.
    `keyboard.rs` tests the clamp and that a frame reads the last height; `the_host_reports_the_keyboard_frame_to_rust`
    pins the observer, the end-frame key, the window conversion, the Rust entry point and that both are installed
    before `sortlens_ios_main`. Interaction: `scripts/maestro/phone-keyboard.yaml` launches, opens Search, types
    `final`, sees the two results with the bar lifted above the keyboard, taps that bar and reaches the Library's
    `All Photos`. On the previous installed build the same walk's tap landed on the keyboard's `123` key (the debug
    screenshot shows the symbols page, not the grid), so the bar was genuinely under the keys; the screenshot on this
    build shows its plate ends at the keyboard's top edge. Gates: `cargo test -p sortlens-mobile --lib` (131),
    `cargo clippy -p sortlens-mobile -p xtask --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full
    `cargo xtask ci` (exit 0), `cargo xtask docs`, `cargo xtask snapshot` (every published output unchanged),
    `cargo xtask mobile ios` (the `aarch64-apple-ios` check, exit 0) and `cargo xtask ios sim` (built, installed and
    launched) with the walk above. Not run: `cargo xtask mobile android` (no NDK on this Mac: `ANDROID_NDK_HOME`
    unset and no `aarch64-linux-android-clang`), `cargo xtask deny` (the AppleDouble advisory-cache parse failure),
    `cargo xtask screenshots` (no desktop scene changed) and the on-device pass (both phones `unavailable`).
    **Not verified:** a real device, a hardware keyboard (no frame is posted), and rotating or backgrounding the app
    while the keyboard is up.

  - **A launch is only reported while the process is still running (2026-12-04, M1 progress).**
    `cargo xtask ios sim` read the report and then printed "launched" even when the app had stopped after its
    first line: a `launch` or `foreground` line plus a dead process looked exactly like a launch, the same
    blind spot the report itself was added to close. `xtask/src/ios.rs`'s `install_and_launch` now keeps the
    pid `simctl launch` answers (`parse_launch_pid`), asks `simctl spawn booted launchctl list` after the
    1.2 s settle for that pid's `UIKitApplication:app.sortlens.mobile[…]` job (`app_is_running`), and fails
    with the app's newest line and pid when the job is gone; a `launchctl` read that fails also fails the
    command rather than assuming health. The success line names the booted device and runtime read from
    `simctl list devices booted` (`booted_simulator`), for example `iPhone 17 (iOS 27.0)`, so a run's OS is
    observed each time instead of repeated from an earlier note. Tests: `a_stopped_app_is_not_a_launch`
    (the pid's own job is this launch; another pid, no job, or a bundle id merely starting with ours is not;
    the pid parse accepts `app.sortlens.mobile: 74452` and rejects an empty or non-numeric answer) and
    `the_launch_names_the_runtime_it_ran_on` (a `-- iOS 27.0 --` header with a `(Booted)` line reads
    `iPhone 17 (iOS 27.0)`; a shutdown-only list names none). Verified live: `cargo xtask ios sim` printed
    `launched app.sortlens.mobile on iPhone 17 (iOS 27.0) (pid 82471); the newest report line is foreground
    at 1796429115181702; the process is still running` and exited 0; running it again while another shell
    terminated the app 0.3 s after its launch made the command exit 1 with `the app wrote foreground at
    1796429158748833 (pid 83352) and then stopped; it is not running`, which the old command could not
    notice. **Not verified:** a process iOS itself ends, and a real device.
- [ ] **M2 — Phone shell and navigation.** Replace the desktop-shaped phone surface with Library / For You / Albums and the separate Search affordance shown in the references. Build correct iPhone safe-area insets, floating bottom navigation and scroll padding, dark/light switching, back navigation, loading/empty/error states and accessibility. Screenshot and interaction tests at several small/large device sizes and light/dark, including status bar, keyboard, landscape and large text. First prove a single responsive Library surface on a real iPhone before expanding it.
  **Progress (2026-11-28): the shell lays itself out inside the phone's safe area.** The iOS host reports UIKit's insets through egui-winit (`SafeAreaInsets` 62 top / 34 bottom on the iPhone 17 simulator, zero on desktop and Android); `App::ui` clamps them (`content_rect`/`safe_bands`), gives the shared shell a child `Ui` over the visible area, paints the reserved strips in the bar chrome instead of end-of-screen black, and passes the bottom inset to the shell so the notice toast rises above the home indicator (`UiState::safe_bottom`). An inset larger than the window never inverts the rect. On device the app's own coordinates are proven right by the log: `insets=SafeAreaInsets(..top 62, bottom 34) screen=[[0,0]-[402,874]] content=[[0,62]-[402,840]]`. Tests: `the_shell_is_laid_out_inside_the_phones_safe_area` (portrait and landscape rects, band edges, the child's clip), `rotation_moves_the_insets_and_a_desktop_keeps_its_window`, `an_inset_larger_than_the_window_never_inverts_the_content_rect`, and the toast test also covers a 390×844 phone with a 34 pt bottom strip. **The blocker this exposed, in the host rather than this layout:** the pinned winit fork's iOS `Window::inner_size()` returns the safe-area size (402×778), so eframe sizes the wgpu surface to 1206×2334 while the window's `CAMetalLayer` is 402×874 with `contentsGravity=resize`; the presented frame is magnified ~1.124× and its bottom ~96 pt (including the shared shell's bottom bar) is cropped. An app-side `pixels_per_point` compensation was tried and reverted: egui's zoom compounds it and it rescales the insets. The fix belonged in the fork (return the window bounds from `inner_size`, keep `safe_area()` separate) or in eframe's surface sizing; the note below records the fix.
  - **The surface-size blocker above is resolved (2026-11-28, M2 progress).** The pinned winit is vendored at `vendor/winit` with one documented iOS geometry patch (`vendor/winit/PATCH.md`): `Window::inner_size()` and `inner_position()` report the window's full screen frame, while egui-winit still reads `keyWindow.safeAreaInsets` independently, so the shell keeps its 62/34 pt layout. eframe now configures the wgpu surface at 1206×2622 for the 402×874 window, matching the `CAMetalLayer`; the ~1.124× magnification and the missing bottom bar are gone. Verified on the booted iPhone 17 simulator (iOS 27.0): `cargo xtask ios sim` built and launched, and the 1206×2622 screenshot shows the Library pill and the whole bottom bar inside the window. Touch reaches the shell: a Maestro tap on `Add Folder…` started a scan, showed the toast `Indexed 0 photos in Documents` and added two notices (the bell badge went 2 → 4). Taps on `Not now` (at its center and at 35% and 45%) and on the Search field produced no visible change; those controls need a follow-up. The bell tap did not open the notices panel. The same screenshot shows the desktop welcome card still wider than 402 pt and clipped at the left; that is the phone-first shell work (M2), not this host fix.
  - **The phone's first screen is phone-shaped, and Files can hand it photos (2026-11-28, M2 progress).**
    The card the 402-point simulator showed was the desktop one: a 420-point promise block inside a 402-point
    window, its icons and borders clipped at both edges. A window narrower than 600 points now paints
    `welcome_add_phone` instead — one column the width of the phone, `Welcome to Sortlens` at 26 points, the
    promises as two wrapped sentences (`Your files stay put` over `No upload, no rename, no moving. Sortlens
    only reads.`), a full-width accent `Add photos` row 48 points tall, a 44-point `Not now`, and the formats
    line wrapped under them; the desktop card is untouched, so 900-point windows keep the layout they had.
    Dismissing the card over an empty library no longer leaves a phone with a blank screen and no way in —
    a phone has no toolbar where the desktop keeps its Add Folder: `phone_add_prompt` keeps `No photos yet`
    and the same `Add photos` action. `Add photos` is the host's existing `Action::PickFolder`, which on iOS
    scans the app's own Documents folder (`places::photo_roots`); the generated bundle now enables
    `UIFileSharingEnabled` and `LSSupportsOpeningDocumentsInPlace`, so that folder is
    `On My iPhone → Sortlens` in Files once it holds an item (iOS hides an empty folder; the 2026-11-29 guide
    keeps it visible) and a photo is read where it lies instead of copied out of reach.
    Verified on the booted iPhone 17 simulator (iOS 27.0, `cargo xtask ios sim`): the 1206×2622 screenshot
    shows the card unclipped and the two full-width rows; a tap on `Add photos` indexed `icon.png` (the
    repository's own app icon, copied into the app's Documents as a fixture — no user photo) and the grid
    paints its thumbnail under `1 photo`, with the notices badge raised; the installed `Info.plist` reports
    both File Sharing keys `true`. **The `Not now` and Search taps recorded above were a measuring error, not
    a shell defect:** the percentages were read off a scaled screenshot preview, so egui received
    `pos=(160,480)` for a card whose `Not now` rect is `[[129,468.7]-[191,492.7]]`; a tap on that centre logs
    `hovered=true clicked=true` and dismisses the card. The `Add Folder…` tap that scanned was measured before
    the safe area moved the card up 14 points, which is why the later taps on the same percentages missed.
    Tests: `the_phones_welcome_card_fits_the_window_and_its_not_now_button_dismisses_it` (every painted word
    inside the phone, the accent row at least 44 points tall and 300 wide, the press dismisses and leaves the
    quiet action), `the_phones_add_photos_button_asks_for_the_phones_photo_folders`, and
    `a_phone_that_dismissed_the_card_still_has_a_way_to_add_photos`; `xtask` holds the two plist keys in
    `the_files_app_can_reach_the_phones_photo_folder`. Accessibility is the open gap: Maestro's
    `tapOn: "Not now"` finds no matching element because egui's accesskit tree does not reach the iOS
    accessibility server, so VoiceOver would read the screen as one element until that bridge exists. Tests: `xtask/tests/vendored_winit.rs` fails if `inner_size` sizes from the safe area again; `cargo test -p xtask` (60 pass), `cargo clippy -p xtask` and `cargo clippy -p sortlens-mobile --all-targets -- -D warnings` pass, and the full `cargo xtask ci` (fmt, clippy, workspace tests and the repository checks) passes.
  - **The phone's controls are in the iOS accessibility tree (2026-11-28, M2 progress).** egui already names
    its custom-painted cells and publishes AccessKit, but eframe builds the platform adapter only with its
    `accesskit` feature, and the phone crate did not ask for it — so UIAccessibility saw one unnamed window.
    `apps/sortlens-mobile` now enables `eframe/accesskit` on the iOS target alone; eframe constructs
    `accesskit_winit`'s adapter, whose iOS backend subclasses the winit view and publishes egui's tree through
    UIAccessibility. The feature is target-scoped because `accesskit_winit` rejects Android's native-activity
    backend (eframe's own `compile_error!`), so a workspace-wide enable would break the APK. Verified on the
    booted iPhone 17 simulator (iOS 27.0): Maestro's `assertVisible: "Welcome to Sortlens"` failed before the
    change (the hierarchy held no named element) and passed after it; the same flow then tapped the named
    `Not now` button — not a coordinate — and asserted `No photos yet`. `cargo xtask mobile` checks both the
    Android target and the `aarch64-apple-ios` device target, proving Android keeps its native-activity
    backend and no accesskit. Test: `the_ios_host_builds_the_accessibility_tree_but_android_does_not` reads
    the phone manifest's target tables. This is the tree, not VoiceOver's reading order: an actual VoiceOver
    pass on a real device remains M10's acceptance work.
  - **The phone's bottom bar is a phone's bar (2026-11-28, M2 progress).** At 402 points the desktop row
    collapsed into a single dropdown naming the current destination, beside the rating pill and the help
    glyph — the desktop's bar wearing a phone. Below 600 points `phone_bar` now paints a 54-point row of four
    fingertip destinations (Library, For You, Cull, Insights), each a 20-point glyph over its 10.5-point name,
    with the current one filled in `t.selection`, and `More` on the end whose popup still lists all nine
    destinations, so the phone gives up width and not reach. The notice toast clears the phone bar's 54 points
    instead of the desktop's 40, and desktop windows (and the 600–820-point collapsed menu) are untouched.
    Test: `the_phones_bar_is_a_thumb_row_that_still_reaches_every_destination` paints the shell in the
    simulator's 402×840 content rectangle, requires each word inside the bar, requires the chosen fill to be
    at least 44 points tall, presses `For You` through the shell and asserts the view changed, then opens
    `More` and finds the five destinations the row leaves out. On the booted iPhone 17 (iOS 27.0)
    `cargo xtask ios sim` built, installed and launched it; the 1206×2622 screenshot shows the row under the
    grid with `Library` filled and the home-indicator strip clear, and a Maestro flow tapped `Insights`,
    `For You` and `Library` **by accessibility label** — every step COMPLETED, the last asserting
    `Welcome to Sortlens`. **Follow-up, fixed 2026-11-28.** That flow could not see `Soft Focus` with the
    menu plainly open: `Popup::menu` nested the popup's accessibility node under `More`, and
    `accesskit_ios` treats a button as a leaf, so every descendant was unreachable by VoiceOver. The menu is
    now built without that parent; the next bullet has the cause, the test and the simulator run.
    `cargo xtask ci` passes; screenshot baselines were not regenerated, because the committed phone set
    is already stale from other agents' uncommitted copy and folding this row in would mix two changes in one
    frame — `cargo xtask screenshots` is that gate. **This is not yet the reference's Library / For You /
    Albums row:** there is no Albums surface to
    name until M5's albums exist, and Search is still the top bar's field rather than a screen of its own.
  - **Search is a phone screen of its own (2026-11-28, M2 progress).** The bar's field is dropped below 140
    points, and that left a 402-point phone with no way to search at all. The bar now carries a magnifier
    (`Icon::Search`, the forty-second glyph) whose tap replaces the bar with `phone_search_bar`: one field
    the width of the phone and `Cancel` on a 52-point bar. The query is the same `state.search` the desktop
    field writes, so the grid narrows as the person types; opening asks for the caret, `Cancel` clears the
    query (without writing it over a folder's remembered search) and gives the bar back, and the desktop
    field and wordmark are untouched. Verified on the booted
    iPhone 17 simulator (iOS 27.0, `cargo xtask ios sim`): a Maestro flow tapped `Search photos` by
    accessibility label, asserted `Cancel`, typed `zzzz` and watched the canvas count fall from `1 photo`
    to `0 photos` — a live filter, not a mock — then tapped `Cancel` by label and asserted the count and
    the bar returned (every step COMPLETED; the fixture was the repository's own `assets/icon.png`, not a
    user photo). Tests: `the_phone_opens_a_full_width_search_field_that_cancel_clears` (390×780: the bar
    has no field before, the glyph opens one whose recorded rect is at least 250 points wide inside the
    52-point bar, typed text lands, `Cancel` closes and clears), and the dock test now counts the extra
    glyph. **Not yet the reference's Search screen:** recents and indexed results are M5's, and a query
    filters the loaded library rather than a search index, so this slice claims the affordance and the
    live filter, not the reference's search semantics.
  - **`More`'s rows are in the iOS accessibility tree (2026-11-28, M2 progress).** The phone bar depends on
    `More` for five destinations, but its popup's painted rows never reached VoiceOver or Maestro.
    `Popup::menu(&response)` anchors the popup area's accessibility node to the trigger (`anchor_widget`),
    and `accesskit_ios`'s element filter makes any node with a click or focus action a leaf, so the `More`
    button hid every descendant from the iOS tree. `phone_more` now builds the same popup with
    `Popup::new(...)` and sets the kind, top-down layout, menu style, gap, width and frame explicitly,
    leaving `anchor_widget` unset; the menu's rows are children of the window instead of the button. The
    paint and the actions are unchanged, and the desktop's collapsed menu still uses `Popup::menu`. The
    trade-off is the keyboard's arrow-key entry into this one phone menu; touch and VoiceOver use their own
    focus, and the desktop menu keeps its keyboard path. Test:
    `the_phones_more_menu_reaches_the_ios_accessibility_tree` enables AccessKit, opens `More` through the
    shell, walks the menu's parents under the same click/focus rule `accesskit_ios` applies, and requires
    `Detail`, `Compare`, `Places`, `Similar` and `Soft Focus` reachable from the window root. It fails
    on `Popup::menu` (the menu's parent is a `Button`) and passes on the new construction. On the booted
    iPhone 17 simulator (iOS 27.0, `cargo xtask ios sim`), a Maestro flow opened `More` and asserted
    `Detail` and `Soft Focus` **by accessibility label**, tapped `Soft Focus`, asserted
    `More, now Soft Focus`, reopened the menu, visited `Insights` and returned to `Library` — every step
    COMPLETED, with the repository's own `icon.png` as the fixture; the 1206×2622 screenshot shows the menu
    unchanged.
  - **The phone reads its Photos library through PhotoKit, on the person's tap and with a bound (2026-11-28, M3 progress).**
    `apps/sortlens-mobile/ios/photos.m` is a small C/Objective-C bridge over PhotoKit; `apps/sortlens-mobile/src/photos.rs`
    asks it for read access and reports the answer as `NotDetermined`/`Restricted`/`Denied`/`Limited`/`Authorized`/`Unavailable`,
    failing closed on a status this build does not know. The host hands its five functions to Rust at launch
    (`sortlens_photos_install` → `sortlens_mobile_register_photos`), so the Rust library has no platform symbols of its own
    to resolve and the app link is where the halves meet. A tap on `Add photos` raises the system prompt once, only when
    the person has not answered; the next frames read the answer and continue automatically, so a grant needs no second
    tap. A denial shows `Photo access is off. Turn on Photos in Settings to use your library.`; a limited choice says
    the library is limited and continues with the assets it covers. The bridge exports at most 120 of the most recent
    image assets (`photos::IMPORT_LIMIT`) as 1400-pixel JPEG derivatives at quality 0.82 into
    `<data dir>/Cache/photos`, with the capture date as EXIF `DateTimeOriginal` and the asset's location as EXIF GPS;
    the file name is the capture time plus the identifier's unique leading characters, so a re-import overwrites the same
    derivative instead of duplicating it. `networkAccessAllowed = NO`, so an iCloud-only asset that is not downloaded is
    skipped and the import's notice reports `Imported n of total`, never a false success. Originals are never copied out
    of place, moved or deleted. The import dir is outside the engine's library dir; when it has files, the app scans it
    with the phone's own folders, one engine scan at a time.
    Verified on the booted iPhone 17 simulator (iOS 27.0, `cargo xtask ios sim`): the prompt shows the bundle's usage
    sentence and the library preview; `Allow Full Access` then indexed all 9 disposable assets (6 stock simulator photos
    plus the repository icon in three rotations) without another tap, and the 1206×2622 screenshot shows their thumbnails
    under `9 photos`. The derivatives are 3.0 MB in total, their names are unique and readable (for example
    `2009-10-09 17-09-20 B84E8479.jpg`), the 1400×930 derivative keeps `2009:10:09 17:09:20` as its EXIF original date,
    and GPS is present on the five assets that have it in the library. Revoking Photos in Settings and tapping `Add photos`
    then showed the off guidance without adding photos. `cargo test -p sortlens-mobile` (30 pass) and
    `cargo clippy -p sortlens-mobile --all-targets -- -D warnings` pass; the `photos` unit tests pin the fail-closed
    status mapping and that an unknown export state is idle, and `xtask`'s `the_photo_bridge_is_built_into_the_host`
    compiles both host sources, requires the five bridge symbols and the registration call in `main.m`.
    **Not yet M3, before the paging slice below:** there is no cancellation of a running export, and no eviction policy for the
    cache; limited-selection changes while the app runs are read on the next tap, not observed live; videos, RAW and HEIC
    are not separately handled (ImageIO decodes what it can, and unreadable assets are skipped); thumbnails are the shared
    engine's, not a new bounded phone cache. The real-device test with a small owner-approved library is still M10's
    acceptance work.
  - **The phone pages past its first 120 photos (2026-11-28, M3 progress).** The bridge used to fetch only the
    newest 120 assets, so a 50k-photo library looked like 120 and the rest had no way in. `sortlens_photos_export_page(directory,
    limit, offset)` now fetches the whole image library without `fetchLimit`, records its size in `g_library_total`, and exports
    only the window `[offset, offset + limit)`; `sortlens_photos_library_total` hands that count to Rust as a sixth registered
    function, so `photos::has_more(next, total)` compares the assets the pages *attempted* (not the derivatives they wrote,
    because an iCloud-only asset must not be retried forever) with the library's own count. The host keeps the offset, advances
    it by each page's attempted count, and sets `UiState::photo_more` only while a page follows; the phone's `More` menu then
    offers `Load more photos` as an accessibility-labelled row, and the tap is the host's `Action::LoadMorePhotos`, so the shell
    never imports or scans for itself. `Add photos` still starts at the newest page, the end of the library withdraws the row,
    and losing Photo access withdraws it too. Pages use the library's current capture-date order, so a library edited between
    two pages can shift an asset across the seam; names are the asset's own, so a re-import overwrites rather than duplicates,
    and a later slice can page by a stable creation-date cursor. The offset lives in memory, so a relaunch forgets where
    paging stopped until another page runs; persisting it, or paging from the cache's oldest capture time, is the next
    bounded step. The new sentences have rows in all six catalogues, and the phone's own
    `the_hosts_words_have_a_row_in_every_catalogue` test holds the list to them.
    Verified on the booted iPhone 17 simulator (iOS 27.0) with **139 disposable assets** (the 9 prior fixtures plus 130 generated
    JPEGs carrying distinct EXIF capture dates, imported with `xcrun simctl addmedia`): `cargo xtask ios sim` launched with an
    empty app container, the first import read **120 photos**, the `More` menu showed `Load more photos`, one tap reported
    `Indexed 19 photos in photos` and the grid read **139 photos**, and a second `More` no longer offered the row (every Maestro
    step COMPLETED); the container held exactly 139 distinct derivatives, and the 1206×2622 screenshots show the count at each
    step. Tests: `the_phones_more_menu_offers_more_photos_only_when_the_host_has_them` (the row is absent by default, appears when
    `photo_more` is set, and its tap yields `Action::LoadMorePhotos`), `another_page_is_offered_only_while_photos_follow_it`
    (0/0, 120/120 and `u32::MAX` never offer a page; 120/121 does), and `the_photo_bridge_is_built_into_the_host` now requires the
    paged signature, the library-total symbol and that the fetch has no `fetchLimit`. `cargo test -p sortlens-mobile` (32 pass),
    `cargo clippy -p sortlens-mobile --all-targets -- -D warnings` and `cargo fmt --all -- --check` pass.
  - **The phone's photo cache has a ceiling (2026-11-28, M3 progress).** Every page writes up to 120 JPEG
    derivatives into `Cache/photos`, and paging a large library had no bound. `apps/sortlens-mobile/src/photos_cache.rs`
    now keeps that folder inside `BUDGET_BYTES` (256 MiB, about six pages or 700 photos): `plan` removes the oldest
    capture dates first, using the bridge's own `YYYY-MM-DD HH-MM-SS` name prefix (the names sort like the clock),
    and stops as soon as the cache fits; the newest dated derivative is never removed, so even a zero budget leaves
    one preview, and a name this build cannot date is kept until every dated derivative has gone. `evict` reads only
    regular files directly in the folder (`DirEntry::metadata` neither follows a symlink nor descends into a
    directory), counts an unremovable file in `failed` instead of aborting, and treats a missing folder as an empty
    cache. The host runs the pass in `import_photo_library` before starting a page and only while no engine scan is
    running, so it never deletes a derivative under a scan; one page is the most the cache can exceed the budget by,
    and a failed pass does not refuse the import. Only `Cache/photos` is touched; originals and the catalog are not.
    Tests: 7 in `photos_cache` (a cache inside its budget, oldest-first order with an early stop, the newest surviving
    a zero budget, undated names waiting behind dated ones, the pass counting bytes and sparing a directory, a missing
    folder, and a symlink's target surviving), 4 of them red before the implementation. `cargo test -p sortlens-mobile`
    39 pass; `cargo clippy -p sortlens-mobile --all-targets -- -D warnings`, `cargo fmt -p sortlens-mobile -- --check`,
    `cargo xtask mobile ios` and `cargo xtask mobile android` pass. **Not verified on the simulator:** the budget is 256 MiB, so watching a real
    eviction needs more than 256 MiB of disposable derivatives; that would test the filesystem, not the policy the
    unit tests pin. Real-device cache behaviour stays M10's acceptance work.
  - **The phone's suggested-keywords sheet is a page (2026-11-29, M2 progress).** It was the last small
    `egui::Window` on the phone besides the shortcut editor: `accesskit_ios` publishes a window's area as one
    clickable leaf named after its title, so `Suggest for the whole library`, `Clear` and `Stop` were painted
    and unreachable to VoiceOver and to Maestro, which finds what the tree names. `crates/ui/src/shell.rs` now
    splits `suggest_dialog` into `suggest_body` plus two hosts: the desktop keeps the resizable 420-point
    window and its 320-point results viewport, while a narrow screen paints the same body through the shared
    `dialog_page` (salt `phone_suggest`), whose own scroll viewport is the results list — a nested bounded
    scroll area would give a thumb two targets that fight and push the header's `Close` above a second
    scrollbar. Red first: `the_phones_suggest_sheet_is_a_page_the_tree_can_read` failed with
    `Suggested keywords names Close: ["Not now", "Add photos", …]` (the window leaf exposes no row); it passes
    with the page, walks the pass button and `Close` from the root under iOS's leaf rule, and presses `Close`
    at its bounds. Gates this tick: 314 `sortlens-ui` tests, the full `cargo xtask ci` (fmt, workspace clippy `-D warnings`, workspace tests,
    and the layers/roots/assets/fonts/version/attribution/a11y/docs/templates/workflows checks),
    `cargo xtask snapshot` (every published output unchanged), and `cargo xtask mobile` for both the iOS
    and Android targets (the NDK was found under the local Android SDK). Not run: `cargo xtask screenshots`
    (the known font-gap failure, and no committed baseline paints a phone dialog). Xcode 27.2 and the booted
    iPhone 17 simulator (iOS 27.0) are present; the paired iPhone 15 is `unavailable`, so the page is verified
    in the tree `accesskit_winit` hands to iOS, not in a device pass.
  - **The phone bar is the handoff's row (2026-11-30, M2 progress).** `(tabs)/_layout.tsx` names
    Library, For You, Albums and Search. The row had Library, For You, Cull and Insights, with Albums
    behind `More` and Search in the top bar. `PhoneTab` now carries two `View`s and the two phone
    screens; the row paints `Library | For You | Albums | Search | More`, Albums opens
    `phone_albums`, Search opens `phone_search` with the caret, and a view tab closes either screen
    first. `More` drops its Albums row and never claims the choice while Search is up; the top bar
    drops the phone glyph and keeps a field only for the palette. Desktop bars, the 600-820-point
    collapsed menu and both pages are untouched. Red first:
    `the_phones_bar_is_a_thumb_row_that_still_reaches_every_destination` failed on
    `Albums is a word in the phone's bar`, then passed by tapping the painted words: Albums speaks
    `Folders`, Search shows `Cancel`, For You changes the view, and `More` still names and opens Cull.
    The search, album, dock-glyph and open-page-tree tests moved to the tab. Gates: 360 `sortlens-ui`
    tests, `cargo xtask ci` (fmt, clippy, workspace tests, docs/assets/a11y/workflow checks),
    `cargo xtask mobile ios`, and on the booted iPhone 17 simulator (iOS 27.0) `cargo xtask ios sim`
    built and launched the bar; a Maestro flow tapped Albums (`Folders`), closed it, tapped Search
    (`Cancel`), cancelled and asserted the bar again, every step COMPLETED, and the 1206x2622 screenshot
    shows Library selected in the row. The two phone screenshot baselines (`phone-charcoal`,
    `phone-sidebar-charcoal`) were regenerated with
    `CRAFT_FONTS_DIR=$PWD/.fonts/craft-fonts` and passing in isolation. The whole screenshot suite is
    not green on this machine: every other scene still differs by 105-315 pixels, the font-drift failure
    recorded before this slice. **Not parity:** Albums and Search are full screens that stand the bar
    down, not the reference's persistent tab bar, and both still read the local catalog rather than the
    server. On-device M4/M6 and M10 own the thumb and VoiceOver pass.
- [ ] **M3 — Local Photos source.** Bridge PhotoKit through a minimal, auditable platform layer; request read permission only on user action; handle denied, limited, granted and revoked access and changes from Settings. Page assets and albums, maintain stable local identifiers, preserve metadata and avoid copying originals by default. Add a bounded, cancelable thumbnail cache and detail loader; handle iCloud-only assets, videos, RAW/HEIC, permission changes and limited-selection updates honestly. Tests include simulator fixtures and a real device with a small user-approved test library; no deleting the user's assets.
  - **Amended 2026-12-04 (SL-J11):** this local Photos source is one of the phone's *two* library sources, not the app's only library. Under SL-J11 the source choice in onboarding and Settings decides whether this source, the owner's computer, or both configured with this one active is the library the shell reads; its permission, paging, identity and cache rules do not change, and pairing never resets this source's cursors.
  **Progress (2026-11-28): the page a relaunch resumes is the page paging stopped on.**
  `apps/sortlens-mobile/src/photos_page.rs` keeps the cursor — how many assets the pages attempted and the
  library's own count when the last page finished — in `photo_page` beside `config.toml`, written as a
  temporary file renamed over the old one, so a process the OS ends mid-write leaves the previous cursor
  rather than half a number. A launch reads it only while Photos may still be read and the saved count says
  a page follows; the row is the same `Load more photos`, and the tap re-reads the library, so a library that
  shrank answers `No more photos in your library` instead of skipping past an offset it no longer has. A file
  this build cannot parse is no cursor at all (paging from a guessed offset could skip a person's photos),
  `Add photos` clears it because that tap is the newest page, and reaching the end of the library removes it.
  Tests: 6 in `photos_page` (round trip, end-of-library and shrunken library, revoked permission, unparseable
  files, the atomic rename leaving no temporary behind, clearing a missing file), 3 of them red first.
  Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2, `cargo xtask ios sim`) over the 139
  disposable assets the previous tick left in its Photos library: a clean container imported 120 photos and
  wrote `120 139`; a relaunch showed 120 photos and `More` → `Load more photos` before any import tap; that
  tap read the remaining 19 → 139 photos and removed the file; another relaunch no longer offered the row.
  `cargo test -p sortlens-mobile` 45 pass, `cargo clippy -p sortlens-mobile --all-targets -- -D warnings` and
  `cargo fmt -p sortlens-mobile -- --check` pass, and `cargo xtask mobile` and the full `cargo xtask ci` pass, so
  Android and the desktop keep their builds (`crates/ui` is untouched, so no committed scene moves). The saved count is a hint from the last page, not a promise:
  a library that grew, or a limited selection that changed, is proven by the page itself when it is read.
  - **A page starts after a photo, not after an index (2026-11-28, M3 progress).** The seam a previous tick
    named is closed: paging used to be an offset into the library's current newest-first order, so a library
    edited between two pages moved photos across the seam (a deletion made the next page start one photo too
    late and skip it; an addition re-read the photo the first page had already written). The bridge now sorts
    the fetches into one explicit total order — newest capture time first, and two photos taken in the same
    second by descending `localIdentifier` — and a page is chosen by the *key* of the last asset the previous
    page attempted: `sortlens_photos_export_page(directory, after_time, after_identifier, limit)`. A null
    identifier is the newest page. The finished page reports its own key through
    `sortlens_photos_export_cursor` and whether any asset follows it through `sortlens_photos_has_more`, so the
    offer of another page is the library's current answer rather than a count saved earlier.
    `apps/sortlens-mobile/src/photos_page.rs` saves that key beside `config.toml` in a versioned four-line file
    (`sortlens-photo-page/2`: time, whether a page follows, identifier), still written as a temporary renamed
    over the old one; the previous build's two-number offset file is *not* read as a key, because an offset is
    not a second and paging from 1970 would skip a library. The host keeps the key in `App` instead of an
    offset, clears the file at the end of the library and on `Add photos`, and offers `Load more photos` only
    while Photos may be read and the page left something behind.
    Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2, `cargo xtask ios sim`): after
    uninstalling the app (its container empty; the Photos library and its 139 disposable assets untouched) and
    resetting the Photos grant, a first tap on `Add photos` imported 120 photos of 139. One disposable JPEG was
    then added to the simulator's library (`simctl addmedia`, a JPEG made from the repository's own
    `assets/icon.png`), making the library 140 with that photo newest. `Load more photos` then imported exactly
    19 more — the derivatives' write times are 120 files at 16:32:55 and 19 at 16:33:41, so **no** file the first
    page wrote was rewritten, which is the duplicate read the old offset paging would have made; the grid read
    139 photos, the oldest derivative (`2009-10-09 17-09-20 B84E8479.jpg`) is present, and the new photo is
    correctly not imported because it is newer than the seam. `More` no longer offered the row, and a relaunch
    still showed 139 with no row — every Maestro step COMPLETED. Tests: the bridge test in `xtask/src/ios.rs` now
    requires the key signature, the explicit sort and the two new exported symbols; `photos_page` keeps six tests
    against the new format (round trip of a fractional second, end-of-library, revoked permission, sixteen
    unparseable files including the previous build's offset pair, the atomic replace, and clearing), and `photos`
    replaces the offset arithmetic test with the whole-key rule (an empty identifier or a non-finite time is no
    cursor) and the off-iOS "no library, no cursor, no page" contract. `cargo test -p sortlens-mobile` 45 pass;
    `cargo clippy -p sortlens-mobile -p xtask --all-targets -- -D warnings` and `cargo fmt --all` pass,
    `clang -fsyntax-only -Wall -Wextra` compiles `ios/photos.m` for the simulator SDK, and `cargo xtask ci`,
    `cargo xtask mobile ios` and `mobile android` are green (Android needs `ANDROID_HOME` set so xtask finds
    the NDK's clang).
    **Not verified:** no real device (the paired iPhone 15 reports `unavailable`), and the deletion side of the
    seam (which skips photos under the old scheme) was reasoned from the ordering, not played out in the
    simulator, because `simctl` cannot delete a Photos asset. The cache bound still holds; a page is the most it
    can exceed by.
  - **A running import stops on the person's tap (2026-11-28, M3 progress).** While the host is
    exporting, the phone's `More` menu replaces `Load more photos` with `Cancel import`
    (`UiState::photo_importing`, set when a page starts and cleared on finished or cancelled); the tap is
    `Action::CancelPhotoImport`, which calls `photos::cancel()` and says `Stopping the import…`. The bridge's
    `sortlens_photos_cancel_export` sets the cancel flag, cancels the PhotoKit requests already in flight
    through their recorded request IDs, stops issuing the rest, and skips writes that have not started;
    derivatives already written stay. State 3 is `Export::Cancelled`. A cancelled page is not a page: the
    host never advances or saves the cursor, and the partial cache folder is scanned so the photos it did
    read appear. The two notices are ordered deliberately — the cancellation sentence is held until the
    partial scan finishes, so `Import cancelled: n photo(s) were read from your library` is what the person
    is left with, and `n` is the derivatives actually written (a new `sortlens_photos_export_written`; the
    progress count also counts requests cancellation cut short and would have said 120 for a 16-photo stop).
    Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2) with 260 disposable assets, the 120
    newest being 3600×2700 fixtures whose EXIF date is 2026-12-01: with the host CPU deliberately saturated
    (24 spinning processes) so the page's fast, thumbnail-bound run could be driven by a real UI driver, a
    Maestro flow tapped `Add photos`, opened `More` (the screenshot shows `Cancel import` beside
    `Reading your most re…` at 0 photos), tapped it, and waited for `Import cancelled: .*` — every step
    COMPLETED. The container held 25 derivatives, no `photo_page` file, and the grid read 25 photos; the final
    screenshot shows `Indexed 25 photos in photos` and `Import cancelled: 25 photo(s) were read from your
    library` — an earlier run of the same flow, before the written counter, stopped at 16 derivatives while the
    notice said 120, which is why the count is now the writes rather than the resolutions. Tests: the shell test
    `the_phones_more_menu_offers_cancel_while_the_host_is_importing` (Cancel while importing, `Load more
    photos` again once idle), `the_export_state_maps_the_bridges_four_answers_and_fails_closed`, the catalogue
    rows, and the `xtask` bridge contract now pins the cancel symbol, `cancelImageRequest:request_id`, the
    issued/sealed/finish machinery, the written symbol and the registration order. `cargo test -p sortlens-mobile`
    45 pass, `cargo test -p xtask the_photo_bridge` passes, clippy (mobile, xtask) with `-D warnings`,
    `cargo fmt --all` and the simulator-SDK `clang -fsyntax-only -Wall -Wextra -Werror` compile are clean, and
    the full `cargo xtask ci` and `cargo xtask mobile` are green — the workspace clippy caught that the desktop
    binary's `Action` match needed the new arm, which now shares `LoadMorePhotos`'s phone-only sentence.
    **Not verified:** a real device (the paired iPhone 15 is `unavailable`), and the *unloaded* cancel timing:
    the page completes faster than Maestro's element lookups on the small library, so the interaction above was
    played with the host under load; cancelling while PhotoKit waits on an iCloud download is untested
    (network access is off).
  - **An import says what it wrote, and names the videos it cannot show (2026-11-28, M3 progress).** The
    finished page's notice used the export's *attempted* count, so a page that wrote 118 derivatives (an
    iCloud-only original, a decode that failed) still said `Imported 120 of 120` — the false success the
    cancellation slice had already removed from the cancel path. `poll_import` now reads `photos::written()`
    and `page_notice` (a four-variant enum) chooses the sentence from the writes: a later page that wrote
    nothing says `No photos were readable from your library`, not `No more photos`, because a library may hold
    only unreadable assets. The bridge also counts the library's **videos** (`PHAssetMediaTypeVideo`, fetched
    once when the page starts at the newest photo) and hands the count over through the seventh registered
    function, `sortlens_photos_library_videos`; a page reads images only, so without it a library of photos and
    videos looked like a shorter photo library. The first page's sentence now carries that gap —
    `Imported {n} of {total} photo(s); {videos} video(s) not shown in this build`, a row in all six catalogues —
    and the sentence is held until the page's scans finish, including folders queued behind the photos scan:
    the frame that ends the photos scan starts the Documents one, and an immediate notice was replaced within
    the same frame. `Import cancelled` already had the hold; both now share `held_import_notice` and one flush
    point after the shell has painted. RAW/HEIC keep ImageIO's decoding and stay quiet when they decode; a
    video is counted and named as a gap, not silently dropped.
    Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2, `cargo xtask ios sim`): the library held
    the earlier 260 disposable photos plus one disposable 1-second H.264 navy clip made with ffmpeg and added
    with `xcrun simctl addmedia` (no user media); a clean container's `Add photos` read 120 photos, the grid
    read `120 photos`, and the bell's newest row reads `Imported 120 of 120 photo(s); 1 video(s) not shown in
    this build`. A `xcrun simctl io booted screenshot` loop around the run captured the same sentence as the
    toast in five consecutive frames (1206×2622), so the notice really is shown, not only recorded. **Maestro
    could not assert it:** the app's iOS accessibility tree carries the labelled interactive widgets, and the
    notice toast and bell rows are painted labels, so an `assertVisible` for the sentence fails while the bell
    visibly shows it; the flow asserts the grid instead. Tests:
    `a_page_reports_the_photos_it_wrote_not_the_ones_it_attempted` (first page, later page, all-unreadable,
    end), the off-iOS assertion that `library_videos()` is 0, the routed key list, and `xtask`'s
    `the_photo_bridge_is_built_into_the_host`, which now requires `sortlens_photos_library_videos`, the video
    fetch and its `cursor == nil` guard. `cargo test -p sortlens-mobile` 46 pass, the bridge test passes,
    clippy (mobile, xtask) with `-D warnings` and the fmt check are clean, and `cargo xtask mobile ios` and
    `mobile android` compile (the Android leg needs `ANDROID_NDK_HOME=$HOME/Library/Android/sdk/ndk/26.3.11579264`;
    without it cc-rs finds no `aarch64-linux-android-clang`, an environment gap, not a code one).
    **Not verified:** a real device (the paired iPhone 15 is `unavailable`), a video being played (this slice
    counts them; decoding is not in the build), and a library of only videos.
  - **What happened is in the accessibility tree, not only on the glass (2026-11-28, M2 progress).** The
    toast and the bell's rows were painted labels with no node behind them — which is why the last import's
    `assertVisible` for the sentence failed while the screenshot showed it. Two causes, both egui's: an area
    is invisible on the frame it is first measured and paints on the next one, and a `Window` is focusable,
    while `accesskit_ios` makes any node with a click or focus action a leaf `UIAccessibilityElement` — so the
    bell's window hid every row painted inside it. `crate::a11y::announce` now gives a painted sentence its own
    node (role `Label`, the sentence as its name, `Live::Polite`), the toast's area is `Role::Alert`, and the
    bell is an anchored area rather than a window — its own header, `×`, rows, ages and `Clear` — so the
    history it paints is history a screen reader can walk; the card keeps the same 340-point look and the same
    actions. Test: `the_phones_notices_reach_the_ios_accessibility_tree` enables AccessKit, raises a problem
    notice and requires the sentence reachable from the window root on the painted frame with a polite live
    region, then clears the toast, opens the bell and requires the newest row and its age reachable with the
    toast gone; the tree walk applies `accesskit_ios`'s leaf rule to every ancestor, so it fails on the old
    window (only `Alerts` reached) and passes on the area. `cargo test -p sortlens-ui` 306 pass,
    `cargo clippy -p sortlens-ui --all-targets` and `cargo fmt --all -- --check` are clean. **Not verified:**
    no simulator or Maestro run this tick — the tree is proven in egui's published output (the same tree
    `accesskit_winit` hands to iOS), not on the phone; a real VoiceOver pass stays in M10.
  - **Progress (2026-11-29, M2): the phone follows its own light/dark appearance.** A phone's OS says whether
    it is light or dark, and a phone-first app should not open charcoal at noon or paper at midnight. A new
    `apps/sortlens-mobile/src/appearance.rs` reads the host's `UIUserInterfaceStyle` answer through
    `sortlens_mobile_register_appearance` — a C function pointer handed in at launch like the PhotoKit ones, so
    the static library still has no platform symbol of its own to resolve — maps 1 to Paper and 2 to Charcoal,
    and `Watch` answers a change once. A new saved id, `theme = "system"` (now the phone's default in `prefs.rs`),
    resolves through the phone's answer; every preset still wins, because a choice made on purpose outranks the
    OS. `ios/main.m` reads the foreground `UIWindowScene`'s trait collection (`UITraitCollection`'s current one
    before a scene exists), registers a `UITraitUserInterfaceStyle` handler on the window
    (`registerForTraitChanges:`, guarded by `@available(iOS 17.0, *)`; iOS 15–16 read the style at launch and on
    the first frame after a resume, not live) which calls `sortlens_mobile_appearance_changed`, and Rust asks
    for a repaint from the context it remembered at launch. Settings paints `Match phone appearance` above the
    presets only where the host can read the style (`UiState::system_appearance`), ticks it instead of a preset
    while following, and `Action::FollowSystemAppearance` persists `system` and applies the current preset at
    once; a preset tap sets `theme_follows_system = false` so the OS cannot override it. All six catalogues carry
    the row. Tests: `appearance::tests` (mapping, resolve, the once-only watch, and the wake reaching a real
    `egui::Context`), prefs' `a_fresh_phone_follows_its_own_appearance_and_keeps_the_desktops_other_choices` and
    `a_preset_ends_the_phone_following_and_the_row_brings_it_back`, shell's
    `the_phones_settings_offer_matching_the_phone_only_where_the_host_can_read_it` (the row paints on a narrow
    shell, its tap asks the host, and a host without a reader offers no row), and xtask's
    `the_phones_own_appearance_is_read_and_a_change_wakes_the_app`, which failed on the old host at
    `static int SortlensSystemStyle(void)`. Clippy `-D warnings`, fmt, `-Wall -Wextra -Werror` clang syntax
    checks for both SDKs, and `cargo xtask mobile` for both phone targets pass. Verified on the booted iPhone 17
    simulator (iOS 27.0, Xcode 27.2): a fresh container opened Paper under a light phone; `simctl ui booted
    appearance dark` re-themed the running app to Charcoal without a relaunch, and `light` brought it back; a
    relaunch while the phone was dark opened Charcoal (the launch-time read); with `theme = "silver"` saved it
    opened Silver under a dark phone and stayed Silver when the phone turned light (byte-identical screenshots).
    **Not verified:** the row's own tap on the phone — the Settings dialog is an egui `Window`, and
    `accesskit_ios` publishes a focusable node as one leaf element (the rule that hid the bell's rows on
    2026-11-28), so Maestro sees none of the dialog's rows and a point tap is swallowed. That is M2's next slice,
    not evidence for the row. iOS 15–16's live change is unproven because the guarded API is absent there; a real
    device and a VoiceOver pass stay M10's.
  - **Progress (2026-11-29, M2): the phone's Settings is a page, and every row on it is an element.**
    `egui::Window` publishes its area as a *clickable* `Role::Window`, and `accesskit_ios` makes any node that
    carries a click or focus action a leaf `UIAccessibilityElement`, returning none of its children: on the
    phone the whole Settings dialog was one element named `Settings`. VoiceOver could reach the title and
    nothing else, and Maestro — which finds what the tree names — could not tap the appearance row the last
    slice had just shipped. The phone now paints a new `settings_page` in `crates/ui/src/shell.rs` instead: a
    plain `Ui` over the whole content rectangle (so it is a container, not a leaf), opaque against the library
    with a drag-sensing cover under it, so a tap on its padding cannot reach the grid behind while the cover
    itself has no action to hide the page. Its title is a named `Role::Heading`, its `Close` a named 44-point
    button in a 52-point header, and its body is the same `settings_body` the window hosts, inside a scrolling
    page that ends where the content rectangle does — no section is a phone-only copy that could drift. The
    desktop and any wide window keep the window and its short-screen ceiling unchanged. Test:
    `the_phones_settings_page_reaches_the_ios_accessibility_tree` enables AccessKit on a 402×874 phone, opens
    Settings through the bar's own named glyph, and walks egui's published tree (the same tree `accesskit_winit`
    hands to iOS) under `accesskit_ios`'s leaf rule: `Close`, `Match phone appearance`,
    `Write XMP sidecars beside photos` and `Back up library…` must be reachable from the window root, the title
    must be a heading with no `Close window` strip beside it, both named controls must be inside the phone's
    content rectangle, and `Close` must shut the page. It failed on the old window with the rows unreachable
    and no `Close`, and passes on the page. `cargo test -p sortlens-ui` 309 pass, clippy `-D warnings`, the fmt
    check, `cargo test -p sortlens-mobile` 72 and `cargo test -p xtask` 73 pass, and `cargo xtask mobile ios`
    type-checks the phone target (`cargo xtask mobile`'s Android half cannot run on this machine —
    `aarch64-linux-android-clang` is not installed, so that path is unproven here, not failing code). Verified on
    the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2) with `cargo xtask ios sim`: a Maestro flow launched
    the app, tapped `Settings`, asserted `Match phone appearance` and `Write XMP sidecars beside photos`
    visible, tapped `Close` and asserted the row gone — every step COMPLETED, which the old window could not
    do, since Maestro finds only what the tree names. The screenshot shows the page's centred title and `×`, the
    hairline under the header, and the sections running the phone's full width. **Open:** the page is not modal
    in the tree (the bar and the grid behind it are still reachable); every other phone dialog (About, Export,
    Apply, Quit, Library health, Recent changes, the shortcut editor) is still a window, and therefore still one
    leaf; the language radios still run past the phone's right edge — all seven names on one unwrapped row,
    which the screenshot exposed; a real device and a VoiceOver pass stay M10's.
  - **Progress (2026-11-29, M2): four more of the phone's dialogs are pages its tree can read.**
    Settings was the first page; About, the quit guard, Library health and Recent changes were still
    `egui::Window`s, and `accesskit_ios` publishes a window's area as one clickable leaf, so each was a
    single element named after its title: `Check library`, `Keep working` and `Export report…` were on
    the glass and unreachable by VoiceOver or Maestro. `crates/ui/src/shell.rs` now has the shared
    `dialog_page` the Settings page was extracted into — the same opaque, drag-sensed cover, 52-point
    header with a named `Role::Heading` title and a named 44-point `Close`, and a scrolling body — and
    `about_body`, `quit_body`, `health_body` and `history_body` are that one body, painted by the
    desktop window and the phone's page alike, so no row is a phone-only copy that could drift.
    `settings_page` is now a fourteen-line caller of the same helper, so its behaviour and its test are
    unchanged. Test: `the_phones_about_quit_health_and_history_dialogs_are_pages_the_tree_can_read`
    opens each door on a 402×874 phone with AccessKit enabled, requires the title to be a `Heading`
    rather than a window leaf, requires `Close` (and `Check library`, `Keep working`, `Quit anyway`
    where the page has them) to be reached from the window root under `accesskit_ios`'s leaf rule,
    requires `Close` inside the content rectangle, and presses it to shut the page. Red first: rerunning
    the same test with the four page branches forced off panicked at `About Sortlens names Close: ["Not
    now", "Add photos", "0 photos", …]` — the dialog's title and every control inside it were absent from
    the tree, which is the defect the page removes. Gates: 310 `sortlens-ui` tests pass, `cargo xtask ci`
    passes (fmt, clippy, workspace tests, a11y/docs/templates checks), and the phone's iOS target
    type-checks (`cargo xtask mobile ios`; `android` is unavailable on this Mac — no NDK). Not run:
    `cargo xtask screenshots` — this Mac has the known font-gap failure, and no committed baseline shows a
    phone dialog; the pages are verified in the tree `accesskit_winit` hands to iOS, not on a simulator.
    **Open:** Export, Apply, the shortcut editor and every confirm-style dialog are still windows and so
    still one leaf each; the page is not yet modal in the tree (the bar and grid behind it remain
    reachable); the language radios still run off the right edge. A real device and a VoiceOver pass
    stay M10's.
  - **Progress (2026-11-29, M2): the phone's destructive confirmations are pages, not windows.**
    The delete confirmation, Recently Deleted, the empty-bin question and the folder/collection/keyword
    confirmation were still `egui::Window`s, and `accesskit_ios` publishes a window's area as one clickable
    leaf named after its title: `Move to the Trash`, `Empty bin` and `Cancel` were on the glass and
    unreachable to VoiceOver and Maestro — the worst place for that, since these are the questions asked
    before files move. `crates/ui/src/shell.rs` now splits each into a caller and one shared body
    (`deleted_body`, `similar_delete_body`, `empty_bin_body`, `confirm_action_rows`) painted by the
    desktop window and the phone's `dialog_page` alike, so the question a thumb answers and the question a
    mouse answers are one implementation. Test:
    `the_phones_destructive_confirmations_are_pages_the_tree_can_read` opens each question on a 402×874
    phone with AccessKit enabled, requires its title to be a `Heading` rather than a window leaf with no
    `Close window` strip, requires `Close`, both delete modes, `Empty bin` and `Cancel` to be reachable
    from the window root under `accesskit_ios`'s leaf rule, presses `Close` to shut each, and presses the
    folder question's own `Remove from library` to prove its answer reaches `Action::RemoveRoot`. Red first:
    with the four page branches forced off it panicked at `Recently Deleted names Close: ["Not now", "Add
    photos", "0 photos", …]` — the title and every control inside it were absent from the tree.
    Gates: 311 `sortlens-ui` tests pass, `cargo xtask ci` exits 0 (fmt, workspace clippy `-D warnings`, 1159
    workspace tests, layers/roots/assets/fonts/version/attribution/a11y/docs/templates/workflows), and
    `cargo xtask mobile ios` type-checks the phone target. Not run: `cargo xtask mobile android` — this Mac
    has no Android NDK — and `cargo xtask screenshots` — this Mac has the known font-gap failure and no
    committed baseline shows a phone dialog; the pages are verified in the tree `accesskit_winit` hands to
    iOS, not on a simulator.
    **Open:** Export, Apply, the shortcut editor, Rename, Tag edit, the cull summary, the receipt, the
    suggest sheet and the move receipt are still windows and one leaf each; the page is not yet modal in the
    tree (the bar and grid behind it remain reachable); the language radios still run off the right edge; a
    real device and a VoiceOver pass stay M10's.
  - **Progress (2026-11-29, M2): Export and Apply are pages too, and a finished export's receipt is one.**
    `Export`, `Export finished` and `Apply cull batch` were the next three `egui::Window`s, and on iOS each was
    one clickable leaf named after its title: the format chips, `Choose folder…`, the delete modes and both
    answers were painted and unreachable to VoiceOver and Maestro — a job's own controls were the words a phone
    could not press. `crates/ui/src/shell.rs` splits each into a caller and one shared body (`export_body`,
    `export_receipt_body`, `apply_body`) painted by the desktop window and the phone's `dialog_page` alike, with
    Cancel travelling out as a flag rather than writing `state.export_open` from inside the body — the captured
    page flag is written back after the body, so the old arm would have reopened the page a thumb had dismissed.
    Test: `the_phones_export_and_apply_are_pages_the_tree_can_read` opens each of the three on a 402×874 phone
    with AccessKit enabled, requires its title to be a `Heading` and no `Close window` strip, reaches `Close`,
    `Original`, `JPEG`, `Cancel`, `Move to the Trash` and `Tag only, move nothing` from the window root under
    `accesskit_ios`'s leaf rule, and presses `Close` to shut each. Red first: it panicked at `Export names Close:
    ["Not now", "Add photos", "0 photos", …]` — the page and every control on it were absent from the tree.
    Gates: 312 `sortlens-ui` tests pass, `cargo clippy -p sortlens-ui --all-targets -- -D warnings` is clean,
    `cargo xtask ci` exits green (fmt, workspace clippy, the workspace suite, layers/roots/assets/fonts/version/
    attribution/a11y/docs/templates/workflows), `cargo xtask snapshot` passes with every published output
    unchanged, and `cargo xtask mobile ios` type-checks the phone target. Not run: `cargo xtask mobile android`
    — this Mac has no Android NDK — and `cargo xtask screenshots` — this Mac has the known font-gap failure and
    no committed baseline shows a phone dialog; the pages are verified in the tree `accesskit_winit` hands to
    iOS, not on a simulator, so this is not an interaction test.
    **Open:** the shortcut editor, Rename, Tag edit, the cull summary, the receipt, the suggest sheet and the move
    receipt are still windows and one leaf each; the page is not yet modal in the tree (the bar and grid behind it
    remain reachable); the language radios still run off the right edge; a real device and a VoiceOver pass stay
    M10's.
  - **Progress (2026-11-29, M2): the phone's record dialogs are pages, not windows.** Rename, the keyword rename,
    the cull summary, the Batch applied receipt and the Moved receipt were still `egui::Window`s, and on iOS each
    was one clickable leaf named after its title: `Save`, `Rename`, `Apply…`, `Keep culling`, `Discard`,
    `Put them back` and `Done` were painted and unreachable to VoiceOver and Maestro. `crates/ui/src/shell.rs`
    splits each into a caller and one shared body (`rename_body`, `tag_edit_body`, `summary_body`,
    `receipt_body`, `move_receipt_body`) painted by the desktop window and the phone's `dialog_page` alike;
    Cancel travels out as a flag rather than writing `state.tag_edit` from inside the body, and the summary's
    `Keep culling`/`Discard`/`Jump to next` arms still write the page flag the caller then stores, so a thumb's
    dismissal is not overwritten by the body. Test:
    `the_phones_rename_keyword_summary_and_receipts_are_pages_the_tree_can_read` opens all five on a 402×874
    phone with AccessKit enabled, requires each title to be a `Heading` and no `Close window` strip, reaches
    `Close`, `Save`, `Cancel`, `Rename`, `Apply…`, `Keep culling`, `Discard`, `Put them back`,
    `Recently Deleted` and `Done` from the window root under `accesskit_ios`'s leaf rule, and presses `Close`
    to shut each — which also proves the receipt's Close clears the engine's receipt. Red first: it panicked at
    `Rename collection names Close: ["IMG_0003.jpg", …, "More", "Insights", "Sortlens"]` — the window had hidden
    every control.
    **Open:** the shortcut editor and the suggest sheet are still windows and one leaf each (the editor is owned
    by its own widget, and the suggest sheet hosts a results list that wants a scroll viewport of its own, so
    both need a considered split rather than this mechanical one); the page is not yet modal in the tree; the
    language radios still run off the right edge; a real device and a VoiceOver pass stay M10's.
  - **Progress (2026-11-29, M2): the phone's photograph is the whole screen.** Opening a photo on a phone
    painted the shell around it — the title strip, the four-destination tab bar with its `More`, the docks —
    and then the detail footer's facts, `Previous`/`Next`, keywords, suggestions and histogram under a picture
    that got whatever was left. Decision 6 makes viewing the one surface that is not the desktop's.
    `crates/ui/src/shell.rs` now has `on_phone` (narrow **and** a bottom safe inset: the inset is what tells a
    phone from a narrow desktop window, which keeps its bars) and `photo_mode` (`on_phone` **and**
    `View::Detail`); `show` stands the title strip, the tab bar, the docks and the far-edge rail down for it,
    and `canvas` paints a zero-gutter `CentralPanel` on black through `photo_view`, which fits the frame
    inside the safe area the host carved out, prefetches the next frame, and paints one glass `Back` named
    `Back to the grid`. `UiState::photo_field` answers the host, and `apps/sortlens-mobile` paints the strips
    outside the safe area **after** the shell has painted, in the picture's black rather than bar chrome — so
    the field runs to the phone's edges and iOS turns the clock white by itself. The way in is a phone's own
    gesture: `cell_gestures` opens the photograph on **one** tap (`on_phone`, no modifier), as the old app
    did, while a desktop keeps click-to-select and double-click-to-open; the tap still sets the selection, so
    `Back` lands on the photo that was being looked at. Test: `the_phones_photograph_is_the_whole_screen`
    frames the 402×874 phone with `safe_bottom = 34` and nothing open, taps the grid cell the tree names
    `IMG_0001.jpg`, requires `View::Detail` with that photo selected, requires the tab bar's destinations
    and `Previous`/`Next` to be absent from the tree, requires `Back to the grid` to have bounds on the
    phone, and presses it to prove the view returns to `View::Library`. Red first: it panicked at `the detail footer is gone while a
    photo is looked at: ["Jump to IMG_0003.jpg", …, "Next", "Previous", … "More, now Detail", …]`.
    Verified on the booted iPhone 17 simulator (iOS 27.0, `cargo xtask ios sim`, 1206×2622 screenshots): one
    Maestro tap on the first tile showed the black field with the glass `Back` and a white clock,
    `assertVisible: "Back to the grid"` passed, and tapping that name returned to the Library.
    **Open:** the footer's facts, keywords, suggestions and histogram have no Info sheet yet (slice 3);
    swipe paging, the swipe-review row over the photo (slice 4) and zoom (slice 5) are not built;
    `View::Compare` keeps the desktop detail layout on purpose, two panes needing their own slice; tapping
    now opens, so building a multi-photo selection with a thumb has no gesture yet (⌘- and ⇧-click are
    desktop-only), and the next slice after the viewer must decide it — long-press, or a Select control in
    the bar; a real device and a VoiceOver pass stay M10's.
  - **Progress (2026-11-29, M2): the viewer's strips come and go, and the filmstrip pages.**
    Decision 6's second slice is in `crates/ui/src/shell.rs`: `UiState` carries `photo_chrome`,
    `photo_chrome_until` and `photo_more_open`; `photo_view` stamps an egui-time deadline on the first
    visible frame (three seconds), asks the host for that deadline, and hides both strips when it passes.
    The top strip is translucent black: a glass `Back` named `Back to the grid`, the frame's place from
    `Engine::position` (`1 of 3`, through the catalogue's `{position} of {total}` and `fmt`), and one
    `More` circle. The bottom strip is a five-slot filmstrip around the selected frame, 52-point active and
    42-point neighbours, each thumb named by its file and paging the selection. The handoff's `viewer.tsx`
    starts `chromeVisible` true, toggles on a single tap after `CHROME_TAP_DELAY` (260 ms, 8 points of slop)
    and draws its filmstrip at 54/40 points; the owner's paragraph adds the timeout and the position label.
    A tap on the picture toggles the strips and keeps the selection; Back returns to the grid with that
    frame still selected. The one overflow row is `Export…`, which opens the real export page with this
    frame in `export_ids`; the facts, keywords, suggestions and histogram wait for the Info sheet. The card
    is not on the strip's clock: an open overflow survives the deadline, closing it starts a fresh three
    seconds, and a thumb closes it. Test `the_phones_viewer_strips_fade_and_a_thumb_pages` opens
    `IMG_0001.jpg` on a 402×874 phone, finds `1 of 3`, `More` and the `IMG_0002.jpg` thumb, hides the
    strips on a tap and requires the preview to
    remain, reveals them on another, taps the thumb and requires `2 of 3` and the second selection, runs a
    frame at `time = 4.0` and requires the strips absent, opens `More` and runs a frame at `time = 5.0` to
    require `Back to the grid` and `Export…` still present, taps `Export…` and requires `export_open`, then
    presses `Back to the grid` and requires `View::Library` with the second frame still selected. Red first:
    `the top strip names the position: ["Back to the grid", "Preview of IMG_0001.jpg"]`. The slice-one
    test's literal "More is absent" assertion now checks the tab bar's own names (`Library`, `For You`,
    `Cull`, `Places`, `Insights`) instead, because the viewer's overflow is a
    real `More`. Verified on the booted iPhone 17 simulator (iOS 27.0, `cargo xtask ios sim`): the viewer
    opened with `Back`, `1 of 6` and the five-thumb filmstrip; a tap on the picture revealed them after they
    had hidden, tapping `final-white.jpg` in the filmstrip moved to `2 of 6` with the white frame active, a
    four-second wait left the clean picture, `More` stayed open past five seconds and closing it restarted
    the three-second clock, `More` → `Export…` opened the real Export page (`1 photo(s)`, `Original`), and
    `Back to the grid` returned to the Library with `final-white.jpg` selected. Gates this
    tick: 316 `sortlens-ui` tests, `cargo clippy -p sortlens-ui --all-targets -- -D warnings`,
    `cargo fmt --all -- --check`, `cargo xtask ci`, `cargo xtask snapshot` (every published output
    unchanged), `cargo xtask mobile ios`, `cargo xtask mobile android` (with the installed NDK 26.3) and
    `cargo xtask ios sim` on the
    booted iPhone 17. **Open:** the hide is immediate, not yet a cross-fade; the strip carries no date or
    place chip yet (the old app's `viewerChromeLabels`), the filmstrip is five frames rather than a
    scrollable strip, and the Info sheet, swipe paging, the review row and zoom remain slices 3–5.
  - **Progress (2026-11-29, M2): the phone's Info sheet carries the footer's facts, keywords, suggestions
    and histogram.** Slice three of decision 6. `UiState` gains `photo_info_open`; the viewer's overflow
    card grows a second row, `Info`, above `Export…`, and both are the same 38-point `photo_overflow_row`
    with a tree name. Pressing it shuts the overflow and its strip and paints
    `crates/ui/src/shell.rs`'s `photo_info_page` over the photograph through the shared `dialog_page`
    (title `Info`, one 44-point `Close`), so the facts, the keyword editor, the metadata's own
    suggestions and the histogram are a page the iOS tree can read rather than an `egui::Window` that
    would be one leaf. The body reuses the panel's own pieces rather than copying them: `info_row` prints
    the `details` rows (kind, folder, size, dimensions, camera/lens/exposure, capture time, rating, flag,
    label, status) and names each row as one sentence; `keywords_editor` is the inspector's chip/add/used-
    elsewhere body, extracted from `tags` so the two cannot drift; `suggestions_list` is the footer's
    buttons under the sheet's own `Suggested` heading; `histogram_widget` draws what the cache measured or
    the sheet says `No preview to measure`. `Escape` closes it, and `Back to the grid` or leaving the
    photograph drops it with the strips. The three new keys (`Info`, `Facts`, `Histogram`) are rows in
    all six catalogues. Keeping `Suggested` inside the footer's wrapped row matters: a first cut put it
    above the buttons, which pushed the footer's shortcut hint out of the measured strip and failed
    `the_detail_view_speaks_the_interface_language`; the footer now paints the label and
    `suggestions_buttons` in one wrapped row, and only the sheet adds its own heading. Test
    `the_phones_info_sheet_carries_the_footer_facts_keywords_and_histogram` opens `IMG_0001.jpg` on the
    402×874 phone, gives it the keyword `harbour`, opens `More` and requires both rows, presses `Info`,
    requires `Close`, `Kind: Image`, `Status: present`, the `harbour  ×` chip, `Add` and the `Info`,
    `Facts`, `Keywords` and `Histogram` headings from the tree, requires the `Info` node to be a
    `Heading` and the sheet's `Close` inside the phone, and presses `Close` to find the same photograph
    still open and selected. Red first: the test failed before the sheet existed — first at the fixture's
    tagged grid label (`the grid names its photographs: [… "IMG_0001.jpg, harbour" …]`, so the tag is now
    added after opening), then at `Dimensions: 64 × 48`, because the fixture's scan leaves width/height
    empty; the sheet is therefore pinned on the facts the fixture carries and on the headings and
    controls. The handoff audit behind the content is in M0 above: its `PhotoInfoSheet.tsx` has the date
    line, camera card, map card and tags, but no histogram or suggestions, and its date/location `Adjust`
    flows are backend `PATCH`es not built here. **Open:** the sheet is not modal in the tree (the same
    M2 item the dialog pages carry), its keyword field is the inspector's shared state, and it paints the
    desktop's `Suggested`/histogram rows alongside the handoff's camera card rather than the handoff's
    map and metadata editors; swipe paging, the review row and zoom stay slices 4–5. Gates this tick:
    317 `sortlens-ui` tests, `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, the fmt check,
    `cargo xtask ci`, `cargo xtask snapshot` and `cargo xtask mobile` for both phone targets. The first
    `cargo xtask ci` failed in `apps/sortlens-server/tests/client.rs`: its two-second window missed the
    five server processes starting together under the workspace's load, although the same suite passed
    alone in 0.4s; the window is now ten seconds, still a bound. Not run:
    `cargo xtask screenshots` (the known font-gap failure, and no committed baseline paints a phone
    sheet). Xcode 27.2 and the booted iPhone 17 simulator (iOS 27.0) are present; the paired iPhone 15
    is `unavailable`.
  - **Progress (2026-11-29, M2): the review row lies over the photograph.** Slice four of decision 6.
    `crates/ui/src/shell.rs` adds `review_mode` (`on_phone` **and** `View::Cull`); `show` stands the title
    strip, tab bar, docks and far-edge rail down for it, and `canvas` paints a zero-gutter black panel
    through `phone_cull_view`, while the host's safe-area strips paint black because `photo_field` is now
    true for review too. The surface keeps the handoff's order and fingertip targets: four drawn controls
    in one glass capsule over the picture's lower edge — Reject (a cross, `t.reject`), Skip (a down
    chevron, white), Undo (an arc, white) and Keep (a check, `t.pick`) — 54 points each with 10-point gaps,
    inside the photograph and the phone's content. A translucent top strip carries `Back` (named `Back to
    the grid`), the `{position} of {total}` place, and a `More` circle whose card holds the desktop
    footer's session actions: `Summary`, `Apply rejects…`, `Move picks…`, `Export picks…` and
    `End session`. Staging is still the safety rule: Keep/Reject/Skip call `engine.cull_decide` and announce
    `a11y::decision_sentence`; Skip is `Deferred`, so it writes no flag and stages nothing for Apply.
    Undo is the handoff's behaviour, not the desktop's step-back: a new `Session::undo` pops a
    `(PhotoId, Option<Decision>)` history that `stage` records only when a decision really changes,
    restores the previous decision, and moves the cursor back to that photo; `Engine::cull_undo` persists
    it, `cull.undo` is in the command registry and the remote allowlist, and the engine's JSON round trip
    covers it; `crates/mcp/src/examples.rs` documents its empty arguments. The snapshot keeps
    `SNAPSHOT_VERSION = 1`, the new `history` field is `#[serde(default)]`,
    so older files load, and `restore` drops entries whose photo is not in the queue. A finished queue
    is a completion surface, not a preview that never loaded: the canvas has no photograph and no drag
    target, paints `Session complete` as a named label, and keeps the row so Undo can step back into
    the queue. The desktop Summary sheet is not opened automatically while the phone review is active
    (it would cover the row and the only way back); the phone reaches it through `More`. Test
    `the_phones_review_row_draws_over_the_photograph` opens `IMG_0001.jpg` on the 402×874 phone with
    `safe_bottom = 34`, requires every shell tab to be absent from the tree, finds the
    `Preview of IMG_0001.jpg` image, and requires `Reject`, `Skip`, `Undo` and `Keep` to have bounds inside it; it taps
    Keep (Pick, advance to `ids[1]`), Undo (Unjudged, back to `ids[0]`), and Skip (Deferred, no flag, no
    staged change), then Keep twice to finish the remaining frames, requires the `Session complete`
    label, and taps Undo there to require `ids[2]` back as Unjudged. It then opens `More`, requires all
    five session rows, taps `End session` and requires no session plus the start screen's `Start culling
    3 photos` and `Back to the grid`. Red first: it
    panicked at `the shell's Library tab is not around the review: ["Photo 1 of 3", …, "Reject  X", …,
    "Library", …]` because the desktop footer was still painting; the completion path was added
    after that passed and first failed at the final Undo because the Summary sheet had opened over the
    row. **Open:** the handoff's rating
    stars/favorite and video badges are not in this row, the queue is the desktop's filtered page rather
    than a folder session, the row is painted rather than a native control, the overflow card closes only
    from its own `More`/action rather than an outside tap, and a real VoiceOver read stays M10's; zoom is
    slice 5. Targeted gates this tick: 45 `sortlens-cull` tests, 144 `sortlens-engine`, 36
    `sortlens-remote`, 318 `sortlens-ui`, clippy with `-D warnings`, the fmt check and
    `cargo xtask snapshot` (the report's published command count moved 104 → 105 for `cull.undo`). The
    full `cargo xtask ci` is green too, including the workspace tests, `xtask a11y` and `xtask docs`.
  - **Progress (2026-11-29, M2): the phone's photograph zooms under two fingers and a double tap.**
    Slice five of decision 6. `crates/ui/src/shell.rs` adds `UiState::photo_zoom`, `photo_pan`,
    `photo_zoom_for` and `photo_tap_at`; `photo_view` still fits the frame, then paints it through
    `phone_zoom_rect` clipped to the viewer's field. `phone_zoom_gesture` reads
    `InputState::multi_touch()`: a pinch scales between 1× and 6× around the fingers' `center_pos`,
    keeping that point fixed, and two fingers moving together pan; one finger pans only while the
    frame is magnified. `phone_pan_for` bounds the centre so the picture never leaves a gap — it
    stays centred on an axis where it is still smaller than the field, and travels only to its edge
    where it is larger. A double tap toggles 1× ↔ 3× around the tapped point; the pair is detected by
    `photo_tap_at` (0.3 s, the handoff's 8 points of slop) rather than egui's `double_clicked`,
    because the tap that opened the viewer can still be inside egui's triple-click window and would
    turn the picture's first tap into a third. The frame change, Back and leaving the viewer reset the
    zoom and pan, and the filmstrip resets before it pages. Evidence from the now-readable handoff is
    `ios-app/app/viewer.tsx`: its `Gallery` takes `doubleTapScale={3}` and `maxScale={6}` (lines
    1561–1562), with `pinchEnabled` and `doubleTapEnabled` off only while a slideshow runs. Tests:
    `the_phones_viewer_zooms_on_a_double_tap_and_a_pinch` opens `IMG_0001.jpg` on the 402×874 phone,
    double-taps 1 → 3 without paging, drags (40, 20) and then (0, 400) to prove panning and the
    13-point vertical bound of the fixture's 3:2 fallback, double-taps back to fit and centre, pinches
    through `Event::Touch` from 20 to 200 points (5× then 6×), and pages with the `IMG_0002.jpg`
    thumb to find fit and centre again; `the_phone_zoom_fits_no_gap_and_stops_at_its_limits` pins the
    clamp, the zero pan at fit, the 3× bounds and that the zoomed rect contains the field. Slice two's
    `the_phones_viewer_strips_fade_and_a_thumb_pages` now waits past the double-tap window between its
    two strip taps and fades at 4.5 s, and a tap on any strip control clears `photo_tap_at`, so a thumb
    or `More` cannot become half of a zoom. Red first:
    the first run failed at `a double tap is the handoff's 3×, not 1` because egui counted the opening
    tap as part of a triple, and the drag then failed at `[40.0 13.0]` because the fixture's empty
    metadata makes `aspect_of` use 3:2 rather than the 4:3 its file has. Gates this tick: the full
    `cargo xtask ci` green (fmt, workspace clippy with `-D warnings`, all 320 `sortlens-ui` tests among
    the workspace tests, layers, roots, assets, fonts, a11y, docs); `cargo xtask snapshot` green;
    `cargo xtask mobile ios` green. `cargo xtask screenshots` failed on 25 scenes because the committed
    baselines record `Ctrl+K` while this macOS host paints `⌘K`; the inspected diff is that glyph and
    the baselines are untouched. `cargo xtask mobile android` is blocked here by a missing
    `aarch64-linux-android-clang`, and `cargo xtask deny` cannot parse a macOS AppleDouble
    `._RUSTSEC-…md` file in its local advisory cache. Neither is a finding about this slice.
    **Open:** there is no momentum or rubber-band at the pan edges, the first tap of
    a double tap still toggles the strips before the pair is known, zoom is presentation only, and a
    real-device pinch and VoiceOver pass stay M10's. Swipe paging with drag-down and system-back
    dismissal is the next entry.
  - **Progress (2026-11-29, M2): the viewer pages with a swipe and leaves on a back.** Slice six of
    decision 6. `UiState` adds `photo_drag_from` (the press a finished drag is measured from) and
    `system_back` (a back the host saw outside a frame). `phone_swipe` classifies the release: 64 points
    sideways is the next or previous frame, 220 points down is the grid, down is the only closing
    direction, and the axis that travelled further wins so a diagonal cannot do both. The 220 is the
    handoff gallery's own dismissal threshold (`ios-app/node_modules/react-native-awesome-gallery/src/index.tsx`
    lines 642–645: `destY` adds a fifth of the release velocity, then closes above 220); this shell reads
    displacement only, which is the simpler reading of the same gesture. Paging is our threshold because
    the handoff's `FlatList` snaps; `viewer.tsx` line 1563 enables swiping and line 1566 supplies
    `onSwipeToClose`. `phone_zoom_gesture` records the press position because egui clears
    `press_origin` on the release frame, and returns the classification; at 3× the same drag is a pan, so
    a zoomed picture is not dismissed by moving it. `photo_page` pages through `Engine::neighbour`, fits
    the new frame and extends the strips' deadline while they are up. Back, the downward drag and the
    system back share `photo_close_to_grid`, which keeps the selection. `photo_system_back` consumes
    `system_back` or Escape before the picture paints and closes the top layer first —
    `dismiss_top_window` (Info, export, the rest), then the overflow card, then the viewer — because
    `keyboard` is not painted while a photograph owns the screen, which is why Escape previously did
    nothing there. iOS: `ios/main.m` installs a `UIScreenEdgePanGestureRecognizer` on the window's left
    edge; an ended rightward pan calls `sortlens_mobile_system_back`, which
    `apps/sortlens-mobile/src/back.rs` counts and wakes, and `App::poll_back` turns into
    `UiState::system_back` on the next frame. `entry.rs` exports the symbol. Android's system back already
    reaches the shell as Escape through the vendored winit keymap, so the same handler answers it. Tests:
    `the_viewer_reads_a_drag_as_a_page_or_a_dismissal` pins the thresholds and the diagonal rule;
    `the_phone_viewer_swipes_between_frames_and_drags_down_to_the_grid` opens `IMG_0001.jpg` on the
    402×874 phone, swipes left to `IMG_0002.jpg` and right again, ignores a 40-point drag and a
    120-point downward drag, leaves on 260 down and keeps the frame selected, proves a 3× drag pans
    instead, closes the Info sheet with Escape before the viewer, and leaves on a `system_back` request;
    `a_system_back_is_reported_once` pins the bridge's counter; xtask's
    `a_system_back_gesture_dismisses_the_phone_viewer` requires the recognizer, the left edge, the Rust
    export and that the window installs it before `sortlens_ios_main()`. Red first:
    `a leftward swipe pages forward` failed with `Some(PhotoId(1))` against `Some(PhotoId(2))`; after the
    swipe worked, the double tap failed at `the double tap zoomed` because the new press handler cleared
    `photo_tap_at` before the click could compare the pair, and clearing it only once a drag begins
    fixed it. Gates this tick: the full `cargo xtask ci` green (fmt, workspace clippy with `-D warnings`,
    all workspace tests including 322 `sortlens-ui`, layers, roots, assets, fonts, a11y, docs, templates,
    workflows); 73 `sortlens-mobile` tests and 74 xtask tests, `cargo xtask mobile ios` green, and
    `cargo xtask ios sim` built, installed and launched the host on the booted iPhone 17 simulator (the
    report's newest line was `foreground`). **Not verified this tick:** the edge pan by hand on the
    simulator or a device (the build and launch prove the host compiles and starts, not that UIKit's edge
    belongs to it), a real VoiceOver
    pass, and momentum or rubber-band at the page seam; the gesture's velocity is not used, so a quick
    short flick at 219 points does nothing where the handoff's projected `destY` would close.
  - **Progress (2026-11-29, M2): the grid chooses several photographs, by a held finger or the bar's `Select`.**
    Slice 7 of decision 6. The handoff's selection is read from `ios-app/app/grid.tsx`: `selectionMode` and
    `selectedIds` (117–118), `exitSelection` (307–310), `toggleSelect` (312–328) — which enters the mode on
    the first photo, toggles a tick afterwards, and leaves when the last one is unticked — and the visible
    `Select`/`Cancel` pill (761–797), which swaps one word for the other. `PhotoGrid.tsx` ticks a cell on tap
    while `selectionMode` is on, and its `onLongPress` starts the mode with
    `delayLongPress={SELECT_ACTIVATE_MS}` (823–840); the constant is 220 ms (56–58). `UiState` carries
    `phone_selecting` (the mode), `phone_press` (the cell a finger rests on and when it went down) and
    `phone_long_pressed` (a release that must not also count as a tap), with `PHONE_SELECT_SECONDS` set to
    the handoff's 220 ms. `phone_press` runs from `cell_gestures` on a phone: it starts the clock on the press
    frame, asks for one repaint at the deadline because a still finger produces no event, and on the due frame
    selects the cell, enters the mode and spends the following release; a finger that moves past the handoff's
    eight points abandons the press to the grid's scroll view, as its own long press does. `grid` clears
    the marker on each new touch. In the mode a tap toggles its cell through `Selection::toggle`, and the
    mode leaves when the run empties. The top bar's `Select` pill is the discoverable door (the phone
    bar's leading control, and the only one while choosing, as in the handoff's selection chrome, and only
    on a phone, never a narrow desktop window); `Cancel` leaves. The bottom bar's tabs are replaced by the
    live count from `selection_count_text` and `Export…`, which sets
    `export_ids`/`export_open` to exactly the ticked run. `open_detail`, another destination, search, a
    widened window, Escape and the host's `system_back` all leave the mode and drop the run, like
    `exitSelection`. The three controls are named `Select photos`, `Cancel selection` and
    `Export the selected photos` in the iOS tree. Tests:
    `the_phones_grid_starts_a_selection_with_a_long_press` holds the first cell for 250 ms (the viewer stays
    shut and the bar reads `1 selected`), ticks a second cell with a tap, unticks both and sees the tab row
    return; `the_phones_grid_selects_and_exports_from_the_bar` enters through `Select`, exports a two-photo
    run, leaves with `Cancel`, enters again and leaves with Escape;
    `the_phones_grid_scrolls_without_starting_a_selection` moves 40 points before the deadline and proves
    no mode and no run. Red first: the held finger opened the
    viewer (`Detail` against `Library`). Gates this tick: `cargo fmt --all`,
    `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, `cargo test -p sortlens-ui --lib` (325
    tests), and `cargo xtask ci` (fmt, workspace clippy, workspace tests, layers, roots, assets, fonts,
    version, attribution, a11y, docs, templates, workflows). Driven on the booted iPhone 17 simulator
    (iOS 27.0): Maestro held the first cell for its default press and read `1 selected`, tapped a second
    (`2 selected`), captured the bar, `Cancel selection` returned the tab row, `Select photos` opened an
    empty run (`No selection`), one tap read `1 selected`, and `Cancel selection` left again. The
    screenshot harness's 390-point scene leaves the safe bottom at zero, so by this test it is not a phone
    and paints no `Select`; the two stale phone frames the runner painted are adopted separately.
    **Not verified:** a drag after the press does not extend the run. The handoff's `TimelineGallery.tsx`
    `beginDragSelect`/`applyDragAt` (740–756, 652–670) computes a range from the first cell to the finger
    through `idsInGlobalRange` on every move, and its in-mode press (120 ms) deselects a range; that
    range-painting is the next selection slice. The handoff's selection overflow menu (the ellipsis with the
    run's actions) is not built; this bar offers export only.
  - **Progress (2026-11-29, M2): the phone's shortcut editor is a page, not the last window.**
    `shortcut_editor_dialog` now chooses `dialog_page` when `state.narrow` and paints
    `ShortcutsDialog::ui` — the same rebinding, conflicts, named sets and JSON import/export body the
    desktop's floating editor hosts — instead of `ShortcutsDialog::show`. The page's header is the
    localized `Keyboard shortcuts` heading and a 44-point `Close`; `Close` cancels the edit exactly as
    the window's × did, and the desktop still gets `show` unchanged. The old window was the last
    `egui::Window` on a phone and `accesskit_ios` published it as one clickable leaf: the red test read
    `Keyboard shortcuts names Close: ["Keyboard shortcuts", "Resize window…", …]` with no `Close`, and
    the page test now reaches `Close`, `Filter:`, `Search:`, `OK` and `Cancel` from the window root under
    the leaf rule. Tests: `the_phones_shortcut_editor_is_a_page_the_tree_can_read` (opened directly on
    the 402×874 phone, heading checked, controls reached, `Close` pressed and `state.shortcut_editor`
    cleared); full `cargo test -p sortlens-ui` 326 passed, `cargo clippy -p sortlens-ui --all-targets
    -- -D warnings` is clean, and `cargo xtask mobile ios` built the host. Open: the page is not yet modal
    in the access tree; a real-device VoiceOver pass stays M10's. The language radios, which ran past
    the phone's right edge, wrapped in the next tick's (2026-11-29) M2 entry below.
  - **Progress (2026-11-29, M2): the language radios wrap inside the phone's Settings page.**
    `settings_body` laid the seven offered languages out in a plain `ui.horizontal`, which never wraps,
    so on the 402-point phone the row ran past the page: the published tree measured `繁體中文` at
    x1 = 419.66 against a screen that ends at 402, and the trailing names were painted off the page where
    neither a thumb nor a screen reader could reach them. The same body is the desktop window's, so the row is now
    `ui.horizontal_wrapped` — one line where there is room, two on a phone. The red test read
    `the page's tree` and failed with `繁體中文 stays on the phone's page: Rect { x0: 375.65625,
    y0: 335.0, x1: 419.65625, y1: 359.0 }`; wrapped, it passes and the row is more than one line high.
    Test: `the_language_radios_wrap_inside_the_phones_settings_page` opens the page on the 402×874 phone,
    walks the published tree for every `Role::RadioButton` named by `I18N.name`, requires all seven, and
    holds each rect inside `PHONE_CONTENT` plus a second-line check. This also answers the plan's open
    ticket (iii); ticket (ii), making the page modal in the tree, follows immediately below.
  - **Progress (2026-11-29, M2): an open phone page is modal in the accessibility tree.**
    `dialog_page` painted an opaque page over the shell, but `show` had already painted the bar and the
    canvas behind it, so their names stayed in the frame's `accesskit_update`: with Settings open the
    tree still published `IMG_0003.jpg`, `IMG_0002.jpg`, `IMG_0001.jpg`, `For You`, `Insights`, `More`,
    `Select photos` and the rest of the shell under the page, and both a screen reader and a
    find-by-name driver could reach the library the page was covering. `phone_page_open` mirrors the
    phone branches of `dialogs`, and `show` skips the bar, the docks and the canvas while it holds, so
    the page `dialogs` paints is the only surface in the frame; closing the page puts the shell back.
    The page also answers Escape and the host's back itself, because the canvas's `keyboard` pass never
    runs, and the key is consumed so the viewer beneath a closed Info sheet does not close too; the
    shell is measured again in the same frame rather than leaving the phone blank for one. The red run
    read `the open page takes IMG_0001.jpg out of the tree: [... "IMG_0003.jpg", "IMG_0002.jpg",
    "IMG_0001.jpg", "More", "Insights", "Cull", "For You", ...]`; the new test
    `the_phones_open_page_stands_the_bar_and_grid_out_of_the_tree` opens Settings on the 402×874 phone
    with three fixture photos, proves the shell's names are gone and the page's `Close` and
    `Match phone appearance` are present, taps where the bar's tab and a grid cell stood and sees no
    view change and no viewer, then presses the page's `Close` and sees the shell's names return.
    Gates: `cargo test -p sortlens-ui` (328 passed), `cargo clippy -p sortlens-ui --all-targets
    -- -D warnings`, `cargo fmt --all -- --check`, the full `cargo xtask ci`, `cargo xtask snapshot`
    and `cargo xtask mobile ios`. Android cannot build on this Mac (the NDK's
    `aarch64-linux-android-clang` is absent), and `cargo xtask screenshots` was not run (the known
    font-gap failure; no committed baseline paints a phone page). Open: the page is modal by
    absence rather than a `Role::Dialog` container, and a real-device VoiceOver pass stays M10's.
  - **A change to the Photos library reaches the phone without a relaunch (2026-11-28, M3 progress).** `More`
    offers `Reload library` above `Load more photos` while `UiState::photo_changed`. The bridge registers a
    `PHPhotoLibraryChangeObserver` when the app launches — not at the first page, which the first simulator run
    proved wrong: a session restored from its snapshot never reads a page, so it never registered and the row
    never appeared — counts `photoLibraryDidChange:` atomically, and Rust's `photos::Changes` turns the count
    into one event per change. `App::watch_photo_library` polls that count while a frame runs (a one-second wake
    when idle, dropped once the row is up) and raises `Your photo library changed while Sortlens was open.`
    once per unanswered change: the first run stacked two sentences because PhotoKit reports a single import as
    several changes, and the pending row already offers the page that covers them all. The row is
    `Action::ReloadPhotoLibrary` → `App::reload_photo_library`, which refuses while a page runs or access is
    gone, forgets the saved cursor (deleting its file) and reads the newest page again — a derivative the
    cache already holds is overwritten, never duplicated. A revoked permission withdraws the row; the desktop's arm says
    reading folders is its own path. Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2): a clean
    install read the newest 120 of 263 photos, `xcrun simctl terminate` + `launch` reopened from the snapshot
    (120 photos, no page read that process), `xcrun simctl addmedia` added one 1600×1200 JPEG dated 2027-05-01
    while the app was frontmost, the bell held exactly one change row (`just now`), `More` painted `Reload
    library` above `Load more photos`, the tap read `121 photos`, and the container held
    `2027-05-01 12-00-00 4561A0F7.jpg` beside the 120 earlier derivatives. Tests:
    `a_library_change_is_news_once_and_a_change_between_reads_is_not_lost` (the counter),
    `a_pending_reload_absorbs_the_changes_it_already_answers` (one sentence per unanswered change), the
    shell's `the_phones_more_menu_offers_a_reload_when_the_library_changed` (nothing before a change; both rows
    with reload above load-more; no reload while a page runs, cancel instead; the tap is the action), the
    catalogue row, and `xtask`'s `the_photo_bridge_is_built_into_the_host`, which now requires the observer
    protocol, `registerChangeObserver:g_library_observer`, the install-time call before the bridge is handed
    over, and `atomic_load(&g_library_changes)`. 48 mobile tests, 307 shell tests, the bridge test, clippy with
    `-D warnings`, the fmt check and the simulator-SDK clang compile pass. **Not verified:** a real device (the
    paired iPhone 15 is `unavailable`), a change while the app is backgrounded (it is heard on the next frame,
    which is what a resume runs), a limited-selection edit (heard, but a newly selected photo older than the
    newest page still needs paging), an iCloud delivery (network is off), and a real VoiceOver read of the row.
  - **The phone removes the previews of photos its library no longer holds (2026-11-28, M3 progress).** The
    observer heard a deletion, the reload rewrote the newest page, and the deleted photo's JPEG stayed in
    `Cache/photos` for ever — the catalog got a new row while the orphan kept its space and its grid cell. The newest page is
    the only fetch that walks the whole library, so it is the page that records what the library still calls each photo:
    `ios/photos.m` builds a NUL-separated list of `SortlensFileName(identifier, creationDate).jpg` — the very names the
    derivatives are written under — appends a `"\\0"` to each, withdraws the previous list when a page starts, and exports
    `sortlens_photos_library_names(char *buffer, int capacity)`. The list reports the size it needs when the buffer is too
    small, so `photos::library_names()` asks once at 64 KiB and again at the reported size instead of guessing a ceiling; it
    answers `None` off iOS, with no newest page this process, with no read access, on a list that does not end in NUL or is
    not UTF-8, and on an empty library — every one of which makes `photos_cache::prune` remove nothing. `prune` takes only a
    direct `.jpg` regular file in that directory whose name the library does not carry, counts a failed removal instead of
    stopping, and survives a missing directory; `App` runs it only when `reloading`, which `reload_photo_library` sets
    only when the page actually started, so `Add photos` never deletes anything, and the pass runs before the page's
    `scan_roots`, so the engine indexes what the cache now holds. The page's own sentence gains
    `; removed {n} photo(s) your library no longer has` — nothing when nothing went — with a row in all six catalogues.
    Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2) with disposable media: a fresh install imported 120
    photos; `com.apple.mobileslideshow` selected and deleted `2027-04-01 11-45-00 D0A1B26B` through Maestro (Select → tap the
    cell → Delete → Delete Photo); the relaunch showed `Your photo library changed while Sortlens was open.`; `More` →
    `Reload library` (the painted rows are not in the accessibility tree, so the tap is a point) left the bell row
    `... 1 video(s) not shown in this build; removed 1 photo(s) your library no longer has`, and the cache diff was exactly
    that photo's preview gone, one 2026-12-01 preview entering the vacated slot, 120 files, the grid at 120 photos. Tests:
    four `photos_cache` cases (a library without a name removes it; an empty list removes nothing; only direct JPEGs are
    candidates; a missing directory is not an error), the off-iOS `library_names() == None`, and
    `a_reload_says_how_many_previews_went`; the red run failed on the stubbed `Pruned::default()` before `prune` existed.
    `xtask`'s `the_newest_page_records_the_librarys_names_for_the_cache_to_compare` pins the signature, the
    needed-size answer, the reset-then-build order before any `requestImageForAsset:`, and that the names come from
    `SortlensFileName` with `.jpg`. 53 mobile tests, the bridge tests, the catalogue tests, clippy with `-D warnings`
    and the fmt check pass. **Not verified:** a re-cropped photo keeps its old JPEG, because its name does not change;
    a pruned preview's catalog row stays `missing` until a later removal pass; a fully empty library removes nothing (a fail-
    closed choice, so a permission glitch cannot wipe the cache); and the painted revision count is a real-device read.
  - **A root from a data container the install left behind is forgotten at launch (2026-11-28, M3 progress).**
    `simctl install` can move the app's whole data container; the catalog moves with it, while its roots stay
    absolute paths into the container that is gone, so the dead `Documents` and `Cache/photos` counted beside the
    live ones (240 photos after one reinstall, 524 after an earlier one). The engine cannot see a vanished root —
    `sync_root` marks every file missing and keeps the root — so the host reconciles before anything scans:
    `places::app_container` recognises the `…/Containers/Data/Application/<id>/…` shape and
    `places::roots_in_previous_containers` returns only a root that is missing *and* under a container other than
    this process's own. `forget_previous_containers` drops exactly those roots through the engine's audited
    `remove_root` in `App::new`, before the first frame. A root merely absent from the current container (a
    restore in progress) is kept, a root that still exists is kept, and a folder outside the sandbox shape stays
    the person's own Remove; the person's originals are never touched and the scan that follows indexes the live
    files. Tests: two `places` cases (the container shape; the narrow rule — an old container's missing root
    dropped, a missing root in this container kept, an existing root kept, a desktop path kept, a data directory
    with no container drops nothing) and the red-first host test
    `a_reinstall_that_moved_the_container_leaves_one_root_and_no_duplicate_photos`: a fixture is scanned under
    `…/Application/OLD/Documents`, the container is renamed to NEW, the catalog's saved root is proved stale, is
    forgotten, and a rescan of NEW counts one photo under one root. 56 mobile tests, clippy with `-D warnings`
    and the fmt check pass. Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2) by a real reinstall:
    `cargo xtask ios sim` moved the data container from `0B18ED70…` to `4B9EC75E…` while the moved catalog still
    named both roots under the dead container; the new build's launch wrote two `removeRoot` ops (seq 246–247,
    with `addRoot` inverses) and the Library read `0 photos`, not the 120 phantom cells those roots held; Maestro then
    tapped `Add photos` and asserted `120 photos`, and the snapshot held two roots (only the new container's
    `Cache/photos` and `Documents`), 120 photos, and no path naming the old container. **Not verified:** a real
    device (the paired iPhone 15 is `unavailable`), and a restore that brings back the same container path (kept
    by design, not played).
  - **A photo that appears below the page seam is read by the newest page (2026-11-28, M3 progress).** A photo
    selected in Photos after the first page (a limited-selection edit) or added with an old capture date sorts
    below the saved cursor: the newest page's 120 assets stop above it and `Load more photos` starts after the
    seam, so no page ever read its derivative. The newest page is the only fetch that sees the whole library at
    once, so the bridge now compares it with the list the previous newest page left: `g_library_names` in this
    process, `Cache/sortlens-library-names` (the same NUL-separated `SortlensFileName` names, written only once
    the delta drained) after a relaunch. A newest page builds its 120-asset window into `run`, then appends
    assets below the window whose names are not in the previous list — or are still owed by a cancelled page,
    kept in `g_delta_pending` — each part up to the same limit (at most 240 a page), with the rest in
    `g_delta_after_run`. The cursor stays the
    window's last asset (`assets[end - 1]`), so the next page resumes at exactly the seam it did before; a cancel
    keeps every pending name, so the next newest page re-reads what the cancelled one did not; a corrupt or
    missing list means no delta, never "every old photo is new".
    Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2) with disposable media: a clean install
    imported the newest 120 of 264 photos; `simctl addmedia` added a 96-pixel JPEG with EXIF
    `2001:01:01 12:00:00`; `More` → `Reload library` left `121 photos`, 121 derivatives including
    `2001-01-01 12-00-00 E3F74D14.jpg`, the names snapshot at 265, and `photo_page` still naming `0A54A505…`
    (time 1796137200, more 1) — the seam, not the oldest photo the run read. Two more `Load more photos` pages
    reached 265 with no duplicate rel names; the page file was cleared at the end. A terminate + relaunch, a
    second `simctl addmedia` dated 2002, and `Reload library` then read exactly one new derivative
    (`2002-02-02 12-00-00 5ED10993.jpg`), leaving 266 photos, 266 names, the same seam and no duplicates — so
    the persisted snapshot, not paging, found it. **This is the "asset appears below the seam" equivalent of the
    limited-selection case:** `simctl` has no photos-limited TCC service, so a real
    `PHAuthorizationStatusLimited` selection is still unverified; the bridge path is the same for both.
    Tests: `xtask`'s `a_photo_that_appears_below_the_seam_is_read_by_the_newest_page` pins the snapshot path,
    parse-before-replace, the below-window/owed rule, `run` iteration, the per-part 120 bound, the pending list
    until a clean finish, the seam at the window end and the snapshot write after the delta settles. 64 `xtask`
    and 56 mobile tests, clippy with `-D warnings`, the fmt check and the simulator-SDK clang compile pass.
    **Not verified:** a real device (the paired iPhone 15 is `unavailable`); a limited-selection edit itself; a
    cancel landing inside a delta page (the pending list is the source contract, not a played scenario); a photo
    whose capture date changes gets a new derivative name, so a reload would read it again and prune the old name.
  - **A video the library holds is a photo the grid can show (2026-11-28, M3 progress).** The page fetched
    `PHAssetMediaTypeImage` only, so every video was counted and named as a gap the grid could never paint. The
    bridge now fetches one `PHAsset` list with `fetchAssetsWithOptions:`, keeps the assets whose `mediaType` is
    image or video (audio has no still and is not a photo), sorts them with the same `SortlensOrder` (capture
    time, then identifier) and sets `g_library_total` from that merged list. The page's one bounded
    `requestImageForAsset:asset` already writes an image as itself and now writes a video as its poster frame:
    the same JPEG derivative with capture date and place in the file, the same names list, cursor and
    cancellation path. `library_videos`, `sortlens_photos_library_videos`, the `videos` arm of
    `PageNotice::First`, its sentence and its six catalogue rows are gone, so the first page again says
    `Imported {n} of {total} photo(s) from your library` with the video counted in the page's total.
    Test: `xtask`'s new `a_video_is_a_photo_the_grid_can_show` pins the merged fetch, the image-or-video
    filter, the total recorded after it, the absence of the second video-only fetch and symbol, the shared
    `requestImageForAsset:` and the names loop over the merged assets; on the old bridge it failed at the
    `fetchAssetsWithOptions` assertion before the implementation. `the_photo_bridge_is_built_into_the_host`
    drops the retired symbol and requires the merged fetch, and the first-page test and routed-key list lose
    their video arms. `cargo test -p sortlens-mobile` 56, `cargo test -p xtask` 65, `cargo test -p sortlens-ui`
    307, clippy (mobile, xtask) with `-D warnings`, the fmt check, the simulator-SDK
    `clang -fsyntax-only -Wall -Wextra -Werror` compile of `photos.m`, `cargo xtask ci`, `cargo xtask
    snapshot`, `cargo xtask mobile ios` and `mobile android` pass. `cargo xtask deny` cannot read its own
    advisory clone on this volume (AppleDouble `._RUSTSEC-…` files, `invalid utf-8`) and `cargo xtask
    screenshots` fails 25 scenes on this Mac's known font gap, neither in a file this slice changed.
    Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2, `cargo xtask ios sim`) with disposable
    media: the Photos prompt read `266 Photos, 2 Videos`; a three-second blue H.264 clip with
    `creation_time=2027-06-01T12:00:00Z` was added with `simctl addmedia`; `Add photos` read 120 of the 268
    assets, the grid read `120 photos`, and the cache held 120 JPEGs including
    `2027-06-01 08-00-00 449BBBFF.jpg` (640×360, mean RGB 0,0,255 — the clip's own frame). `Newest first`
    painted that poster as the first grid cell under its name and the bell's newest row read
    `Imported 120 of 120 photo(s) from your library`, with no video clause. `Load more photos` read the
    second 120 (`240 photos`), and a terminate + launch restored `240 photos` with exactly one copy of the
    poster; every Maestro step COMPLETED. **Not verified:** a real device (the paired iPhone 15 is
    `unavailable`); deleting the clip and watching the reload prune its preview (the names list walks the
    merged assets and the earlier prune proof stands, but this tick did not play the deletion); video
    playback, media badges and a library of only videos; an iCloud-only video (network is off).
  - **An import counts only what it wrote, and finishes on a photo it cannot deliver (2026-11-28, M3 progress).**
    Two accounting holes sat in the page's result handler, `apps/sortlens-mobile/ios/photos.m`. `SortlensWriteJPEG`'s
    answer was ignored, so a derivative the disk refused still advanced `g_export_written` and the notice claimed
    a photo the grid did not hold. And the handler returned early on every degraded answer, assuming a final one
    always follows; an original that lives only in iCloud answers with a degraded stand-in while
    `networkAccessAllowed = NO`, so that asset never resolved and `SortlensFinishIfDone` (`done == issued`) left the
    import `Running` for ever, with `Cancel import` the only way out. The handler now reads `BOOL settled` from
    `PHImageResultIsInCloudKey`, `PHImageCancelledKey` and `PHImageErrorKey`: a degraded answer that is also terminal
    resolves the asset without writing the stand-in, a degraded answer that is not terminal still waits for the
    final image, and the written counter advances only inside `if (written)`. Test: `xtask`'s
    `a_photo_the_page_cannot_deliver_still_finishes_the_page` pins the three terminal keys inside the degraded guard
    and the write-result guard; it failed on the old bridge at the `PHImageResultIsInCloudKey` assertion.
    **HEIC probe (the item the plan named next):** a disposable 1400×1050 HEIC carrying EXIF `Orientation 6` and
    `DateTimeOriginal 2027:09:01 12:00:00` was added with `simctl addmedia` to the booted iPhone 17 simulator
    (iOS 27.0, Xcode 27.2). `Add photos` imported it as `2027-09-01 12-00-00 520D5C4C.jpg` at 1050×1400 with red at
    the top and blue at the bottom — upright, the orientation applied — because `requestImageForAsset:` returns an
    already-oriented `UIImage` (the stored asset keeps its 1400×1050 pixels plus the tag). The "portrait photo lies
    on its side" hypothesis was therefore tested and **rejected**: no orientation code shipped, and the derivative
    keeps its EXIF capture date. **RAW is still unverified:** this Mac has no disposable DNG and the paired iPhone 15
    is `unavailable`; RAW reaches the same PhotoKit path, so the HEIC result is the closest available evidence, not
    proof. Verified end to end on the simulator after `cargo xtask ios sim`: the reinstall moved the container again,
    so the app opened `0 photos`; a Maestro `Add photos` imported `120 photos`, and `More` → `Load more photos`
    reached `240 photos` (every step COMPLETED); the cache held 240 JPEGs with no zero-byte file (129 MB), and the
    HEIC derivative's quadrant means were (222,29,30) at the top and (30,60,220) at the bottom. **Not verified:** a
    real device; an iCloud-only asset (a simulator library is local, so the terminal-degraded branch is pinned by the
    bridge test, not played); a write the disk actually refuses (no full volume); RAW.
  - **Files is a door, and coming back reads it (2026-11-29, M3 progress).** A fresh install's `Documents` folder was
    empty, and iOS 27 hides an empty file-sharing folder: `On My iPhone` was empty and the app had no door in Files.
    `run` now writes `Put photos here.txt` with `create_new`, once, never replacing a file a person put there. A file
    dropped in while the app is away changes the folder's entry count and modification time but raises no
    notification, so the scene delegate counts activations in a C11 atomic
    (`sortlens_mobile_register_activation`), `activation::Generation` answers each count once, and
    `places::FolderWatch` compares the app's own folders on that frame and scans only the ones that moved. The
    stamps are saved in `own-folders.tsv` beside the library, so a process iOS ended in the background still
    compares them on its next launch.
    `poll_activation` waits while an import or scan owns the engine, so a resume cannot replace a queue it did not
    create. The welcome sentence now says the photos appear on return, in all six catalogues. Verified on the
    booted iPhone 17 simulator (iOS 27.0, Xcode 27.2, `cargo xtask ios sim`): after uninstall/reinstall `Documents`
    held only the guide and Files showed `Sortlens`, `1 item`; two disposable solid-colour JPEGs (red, then green)
    copied into that folder from the host while the app was away appeared as `1 photo`/`Indexed 1 photo in
    Documents` and then `2 photos`/`Indexed 1 photo in Documents` on return through the Files status bar, without a
    relaunch (the second return also proved only the new file was scanned). A process ended with `simctl terminate`
    caught up on its next launch: a copy made while it was gone was indexed without `Add photos` (`4 photos`), and
    the next such copy did the same (`5 photos`), because `own-folders.tsv` carries the stamps across processes and
    a launch is now an accepted activation. Tests:
    `a_phone_folder_gets_one_guide_and_a_person_keeps_their_own_file`,
    `a_folder_is_scanned_once_after_a_photograph_appears`, `a_folder_stamp_survives_a_relaunch`,
    `a_generation_is_one_return_to_the_front`, and xtask's
    `returning_from_files_is_a_counted_activation`. **Not verified:** a real device (the paired iPhone 15 is
    `unavailable`); a copy made by the Files UI itself (the folder and guide were driven by eye; the writes were
    host copies into the same folder); the limited-selection case.
  - **Next slice:** the limited-selection case that reaches past the newest page. RAW stays unverified until a
    disposable DNG (or a device that has one) is available. The handoff folder still answers `Operation not
    permitted`, so M0 stays blocked; do not write its parity matrix from screenshots.
- [ ] **M4 — Library and viewing.** Date-aware Years/Months/Days/All Photos and virtualized grid, counts, selection/filter and photo detail, matching the audited reference semantics. Define sort, time zone, missing dates, edits and media badges. Test pagination, 30k+ assets, bounded memory, fast scrolling, restoration and source switching; exercise representative taps and VoiceOver on device.
- [ ] **M5 — Albums, Search and For You.** Implement reference-backed album hierarchy/counts, navigation and local/remote semantics; indexed, debounced search, recents/clear and useful empty/error states; memory and highlight cards with reproducible grouping and privacy-safe local processing. Test counts and results against known fixtures, permission changes and offline states, then verify the flows on device. Do not invent smart-album or search behavior before M0.
  **Progress (2026-11-29): the first local rung of the album hierarchy is a phone page, not a squeezed
  sidebar.** The audit above (`albums.tsx`) is the reference, and the phone's `More` now carries an `Albums`
  page (`phone_albums_page` in `crates/ui/src/shell.rs`) that lists the engine's roots as **Folders** —
  each row's count, with `· away` when the volume is not mounted, and a favourite star — and
  `engine.collections()` as **Collections** with their counts, favourites first as that call returns them.
  Tapping a row scopes the grid exactly as the sidebar does: a folder clears the collection, sets `root` and
  restores its saved sort/search through `folder_scope`; a collection clears the root, sets
  `collection_filter` and its saved `sort`/`search`; both land on `View::Library`. The page is a
  `dialog_page` on the same terms as the viewer's, so it covers the shell and is modal in the tree; `Close`
  and the system back close it, and `show()` clears the flag when the window widens so the desktop is
  untouched. The red test `the_phones_albums_page_lists_scopes_and_opens_one` first failed to find `Albums`
  in `More` and now reads the page's `Folders`, `Collections`, `Field notes, 1` and `photos, 3`, opens the
  collection to one grid cell and the folder back to three, and closes on Escape. Still M5's: search, For
  You, the handoff's albums-page rows this engine cannot back (the `People` row waits on M8's face
  groups; the `Places` row landed 2026-12-03), the create/upload/auto-upload menu and the server
  semantics, each after its own audit; the phone's people page remains M7/M5 work, and M7's map canvas is not on the phone's path (its
  places page landed 2026-11-29).
  **Progress (2026-11-29): the phone's search screen is the handoff's Recents page, and its results
  name their count.** The audit above (`search.tsx`, `recentSearches.ts`, `SearchChromeContext.tsx`)
  is the reference. On a narrow screen with `phone_search` up, `crates/ui/src/shell.rs` now paints
  the screen's body itself: an empty query shows `Recents` (20 pt), a right-aligned `Clear` pill only
  when the list has rows, the handoff's `Searches you run will appear here` sentence when it does
  not, and a scrollable list of remembered queries as named rows; a row sets the query, scopes it to
  the library (or keeps the collection), clears the selection, moves itself to the front and takes
  the caret. A committed query (Enter, or the field losing focus to something that is not `Cancel`)
  is remembered too, and `Cancel` still abandons it. The results state paints
  `{n} results for “{query}”` above the ordinary results grid, and the existing no-match card when
  the count is zero. `UiState::recent_searches` is trimmed, case-insensitively de-duplicated and cut
  at `RECENT_SEARCHES_MAX` (12), the handoff's `MAX_RECENT`; `remember_recent_search` and
  `forget_recent_searches` are the only writers. A phone has no AsyncStorage, so the list persists in
  `config.toml`: `apps/sortlens-mobile/src/prefs.rs` gained a `Search { recents }` section,
  `PhonePrefs::apply` restores it on launch, and `remember_searches` writes only when the list changed;
  `App::ui` calls it after `sortlens_ui::show`, so a commit or a `Clear` is in the file that frame.
  The red test `the_phones_search_screen_lists_recent_searches_and_clears_them` read no `Recents`
  line with the branch disabled and passes with it: it opens the screen, reads the empty sentence,
  types `beach` and presses Enter (one remembered row, `0 results for “beach”`), paints an older
  `sunset` above it, taps the `beach` row back to the front, then presses `Clear` and reads the empty
  sentence again; `a_recent_search_moves_to_the_front_and_stops_at_twelve` pins trimming, the
  case-insensitive move and the twelve-row cap, and `the_recent_searches_survive_a_relaunch` pins the
  file round trip including the empty list. The four new literals have rows in all six catalogues.
  **Progress (2026-11-29): the phone's For You is the handoff's card feed, at the reference's floors
  and words.** The audit above (`(tabs)/for-you.tsx`) is the reference. On a narrow screen
  `crates/ui/src/shell.rs` now paints a page of its own (`phone_for_you`, called from `for_you_view`
  when `state.narrow`): a 28-pt `For You` over a 13-pt subtitle that joins `{n} Album`/`{n} Albums` and
  `{n} Memory`/`{n} Memories` with ` · ` and falls back to `Personal picks`, then one vertically
  scrolling feed of cards — memories first, in `engine.memories(None)`'s display order (On This Day,
  this week, forgotten), then the keyword albums — each a 0.55-aspect cover over a 20-pt title and a
  14-pt detail. The albums are `for_you_albums()`: `engine.tag_vocabulary()` filtered at the
  handoff's `MIN_TAG_USAGE` (20, `FOR_YOU_MIN_TAG`), sorted by use then lower-case name and cut at
  `FOR_YOU_TOP_TAGS` (8); each cover is `for_you_album_cover()`, the first photograph the keyword's
  filter returns; and a tag's title is `title_case()`, this repo's `toTitleCase`. The empty state is
  `Nothing to resurface yet` over the handoff's sentence adapted to what this phone has:
  `For You shows keywords used on at least 20 photos, and memories when available.` A card is one
  control the way the handoff's `Pressable` is: a memory's card selects its first photograph and
  opens the viewer, a keyword's card scopes the grid to that tag (folder, collection, selection and
  both searches cleared) and lands on `View::Library`. The card's two lines are painted rather than
  labels, because a label is a widget and would take the card's own hover and click — `nav_row`'s
  lesson.
  The red test `the_phones_for_you_feed_opens_an_album_and_a_memory` first failed to find
  `Personal picks` while the phone still painted the desktop table; it now builds twenty tagged JPEGs
  and one 400-day-old capture in a disposable temp folder, reads the empty fallback, adds a `beach`
  tag to all twenty, reads `1 Album · 1 Memory`, taps the memory's title and finds `View::Detail` on
  that photograph, returns to the feed, wheels it 400 pt (two cards are taller than the content area,
  so the album card starts under the fold), taps `Beach, 20 photos` and reads `View::Library`,
  `tag_filters == ["beach"]`, an empty root and collection, and twenty grid cells. The six new
  literals (`{n} Album`, `{n} Albums`, `{n} Memory`, `{n} Memories`, `Personal picks`, and the
  empty sentence) have rows in all six catalogues.
  **Progress (2026-11-29): the phone's Places page reads the map's clusters as rows.** The audit
  above (`places.tsx`, `mapClustering.ts`) is the reference. On a narrow screen `More`'s `Places`
  destination now opens `phone_places_page` in `crates/ui/src/shell.rs`, a `dialog_page` titled
  `Places` that lists `engine.places(PHONE_PLACES_ZOOM)` — the engine's densest-first clusters,
  grouped at a fixed town-scale zoom of 9 — each row `nav_row`'s pin, the gazetteer's name (when
  `places.txt` names the point within `LABEL_KM`) or `places::coordinate_label`'s `50.82N 0.14W`,
  and `{n} photo`/`{n} photos`. A tap expands the row: a named place also paints its coordinate in
  10.5-pt faint text (as an announced label), then a three-column, 6-gap, square-tile grid of that
  cluster's photographs, each a labelled button. A tile tap selects that photograph, closes the page
  and opens the viewer on it; Escape first closes the expanded place and then the page, and `show()`
  clears both flags when the window widens. `UiState::phone_places` and `UiState::phone_place` carry
  the page and its open place (the cluster's centre, which is stable across frames), `phone_page_open`
  stands the shell down, and `activate_view` diverts every route to `View::Places` on a phone, so the
  desktop map is never painted at 402 points. The empty state is the shared map's `No photo has a
  location yet` over its EXIF sentence; no new catalogue keys were needed. The red test
  `the_phones_places_page_lists_locations_and_opens_one_photograph` first read no page at all; it now
  builds four disposable JPEGs (two Brighton frames 0.02° apart, one Sydney, one without a location)
  plus a `places.txt` naming Brighton, opens `More` → `Places`, reads `3 photos`,
  `Brighton, 2 photos` and `33.87S 151.21E, 1 photo`, stands the shell down, opens Brighton to its
  two photographs (and only those), presses Escape to collapse it, then opens `BRIGHTON_1.jpg` in
  `View::Detail` and checks the selected id is that file. **Still M7's:** the map canvas itself —
  tiles, attribution, consent, style menu, locate — which the phone deliberately does not paint.
  **Still M5's:** the handoff's People row (no face groups in this engine, per the M0 audit); its
  server-only sections; search thumbnails, semantic search and server-page paging, which wait on M8/M9
  or on a local index the phone does not have yet. Next: stats (`stats.tsx`), then the album page's
  server-only sections and the server client.
   **Progress (2026-11-29): the phone's Stats page is the handoff's dashboard, read from the local
   catalog.** The audit above (`stats.tsx`, `shared/api-types/index.ts`, `actions.py`) is the
   reference. On a narrow screen `View::Insights` is now `UiState::phone_stats`: `activate_view`
   diverts every route to the view — `More`'s `Insights` row, the palette and keys — and `show`
   adopts the page when a window narrows with the desktop Insights view up, so the three-column
   dashboard is never painted at 402 points. `phone_stats_page` is a `dialog_page` titled
   `Insights` whose one scrolling column is `Overview` (nine 2×2 figures: Library, On disk, Videos,
   With GPS, Folders, Collections, Picks, Rejects, Missing), `Highlights` (the desktop strip's
   busiest month/day, most-used camera and no-capture-date facts), `Months` (the shared twelve-column
   chart and `Busiest: …` sentence, extracted as `month_chart` so desktop and phone cannot drift),
   `Cameras` and `Keywords` (bar rows with the unnamed remainder), and the desktop dashboard's own
   `Ratings`, `Labels` and `Kinds`. A running recount paints the shared `Counting — n of m` line
   (also extracted, `insights_progress_row`). `phone_page_open` stands the shell down,
   `dismiss_top_window` closes the page on Escape or the host's back, and widening clears the flag.
   Three new literals (`Overview`, `Highlights`, `With GPS`) have rows in all six catalogues.
   The red test `the_phones_stats_page_reads_the_library_as_cards` first read
   `the page names Overview: [...]` while the phone still painted the desktop dashboard with the
   shell's bar behind it; it now sets three October 2024 capture dates, opens `More` → `Insights`,
   reads `Overview`, `Highlights`, `With GPS`, `Months`, `Cameras`, `Ratings`, `Kinds`,
   the highlight sentence `October — 3 photo(s) · mostly Autumn` and `Busiest: October · mostly
   Autumn`, checks the shell's `For You` is gone, closes on Escape to find it back, and reopens from
   `More` to the same cards. **Still gaps, by the audit:** review progress, Space Freed, weekday,
   peak-year and per-format/byte-split cards need the Mac's decisions and format tables; there is no
   pull-to-refresh or top-10 `Show All`, because the page reads the local catalog each frame and
   scrolls every row. Gates this tick: the targeted test, 335 `sortlens-ui` tests, clippy, fmt and
   the full `cargo xtask ci` exit 0. Next: the album page's server-only sections
   and the server client; a real-device VoiceOver pass stays M10's.
   **Progress (2026-11-29): the phone's Albums page chips the library's keywords.** The audit above
   (`(tabs)/albums.tsx` 622–644 and `styles.chips`/`styles.chip` 751–765) is the reference, and the
   page now closes with a `Keywords` section over `engine.tag_vocabulary()` — the engine's own
   densest-first order, which is the order the handoff's `listTags({ limit: 40 })` arrives in, capped at
   the same forty by `PHONE_KEYWORD_CHIPS`. Each chip is `keyword_chip`: a hairline capsule at
   `t.card` with the handoff's sixteen-point radius, twelve points of side padding and seven above and
   below, the name at 13 points and its count at 11 in the muted colour six points after it, and a
   hover fill. The words are painted rather than labels, for `nav_row`'s reason — a label inside the
   capsule would take the pointer's hover and with it the chip's click — and the chip's one accessory
   name carries both, `beach, 2 photos` / `harbour, 1 photo` through the shared `photos_sentence`.
   The section's heading count is the library's whole vocabulary while the chips stop at the handoff's
   limit, exactly as the handoff caps its own list. A tap is a new `AlbumScope::Keyword` arm: it clears
   the root, folder, collection, selection, typed search and library search, sets `tag_filters = vec![tag]`
   and lands on `View::Library`, the same stand-down the For You album card makes. A library with no
   keywords paints the catalogue's existing `No keywords yet.` rather than the handoff's `No tags yet`
   — the app's own word for tags, already translated in all six catalogues, so this slice adds no
   untranslated literal. The red test `the_phones_albums_page_chips_keywords_and_opens_one` first read
   `the page names the section: [... "Collections", "photos, 3" ...]`; it now opens `More` → `Albums`
   on an untagged library to read `Keywords` and `No keywords yet.`, tags two frames `beach` and the
   third `harbour`, reopens the page to read `beach, 2 photos` and `harbour, 1 photo`, taps the chip
   and checks the page is put away, `tag_filters == ["beach"]`, no root, no collection, no typed search,
   `View::Library`, two cells in the engine's page, both beach cells in the tree and the harbour frame
   absent. Gates this tick: the targeted test, 336 `sortlens-ui` tests, the fmt check, and `cargo
   xtask ci`, `cargo xtask snapshot` and `cargo xtask mobile ios` each exit 0, plus the Android check
   (`cargo xtask mobile android`) exit 0 once `ANDROID_HOME` names the SDK — this shell exports no NDK
   variable, and without one cc-rs cannot find the NDK's clang.
   **Progress (2026-11-29): the phone's Albums page lists the handoff's `Utilities` rows over the
   local questions.** The audit above (`(tabs)/albums.tsx` 581–620) is the reference. The page now
   puts a `Tools` section of six rows, in the handoff's order, between `Collections` and
   `Keywords`: `Insights` (its `Stats`), `Cull` (its `Swipe`), `Rated` (its `Favorites`, a
   star floor of one), `Recents` (its `sort: exif_date, order: desc`), `Picks` and `Rejects`
   (its `Picks` and `Recycling Bin`). Each row names the page or question the app already has, so
   the section adds no untranslated literal and no second word for one destination; the heading is
   the catalogue's own `Tools`, already translated in all six catalogues. A tap is a new
   `AlbumScope::Tool` arm: like a keyword chip it first clears the root, folder, collection,
   selection, typed search, library search and tag filters, because a Stats page or a cull queue
   narrowed to one folder would answer a smaller question than the row asked; then `Insights` opens
   the one-column `phone_stats` page, `Cull` calls `open_cull` so the review queue starts, the two
   flag rows call `apply_source`, and `Recents` applies `Source::All`, drops the all-selected flag
   and sorts `Sort::Newest`. The red test
   `the_phones_albums_page_lists_utilities_and_opens_them` read
   `the page names Tools: ["No keywords yet.", …, "Collections", "photos, 3", …]`; it now opens
   `More` → `Albums` on a three-frame library with one star, one pick and one reject to read
   `Tools`, `Insights`, `Cull`, `Rated`, `Recents`, `Picks` and `Rejects`, then taps each in
   turn and checks the star floor with its one starred cell, `flag_filter` for both flags with their
   one cell each, `Sort::Newest` over every frame with nothing selected for Recents, `phone_stats`
   for Insights, and `View::Cull` with a live `engine.cull()` queue for Cull.
   **Landed with this slice:** the previous run's uncommitted `Keywords` chips and their notes (the
   progress block above and the `crates/ui/src/shell.rs` code it describes) were left in the working
   tree when that run stopped before its commit; this run re-read them, re-ran their test green, and
   lands them in the same commit rather than leaving them to be redone.
   Gates this tick: the targeted test red then green, 337 `sortlens-ui` tests, the fmt check,
   `cargo xtask ci` (workspace clippy, workspace tests, a11y, docs and the rest) exit 0,
   `cargo xtask snapshot` exit 0, `cargo xtask mobile ios` exit 0, and `cargo xtask mobile
   android` exit 0 with `ANDROID_HOME=~/Library/Android/sdk` (the earlier note that this shell
   found no NDK is stale on this box). Not run: `cargo xtask screenshots` (opt-in GPU baselines,
   the known font-gap failure) and a real-device interaction pass; Xcode 27.2 and the booted
   iPhone 17 simulator (iOS 27.0) are present, but simulator screenshots would not stand in for
   one.
   **Progress (2026-11-30): the phone's Albums page lists the handoff's `Media Types` over the
   catalog's kinds.** The audit above (`(tabs)/albums.tsx` 559–579) is the reference. The page now puts
   a `Media Types` section between `Collections` and `Tools`, with the handoff's three rows in its
   order: `Photos` (the engine's `MediaKind::Image`), `RAW` (`Raw`) and `Videos` (`Video`). Each
   row carries the number of the library's files of that kind, which the handoff's rows do not (its
   subtitle is a sentence), because the phone's `nav_row` has one accessory and the count answers the
   row's question; the handoff's descriptive subtitles are not painted. A tap is a new
   `AlbumScope::MediaType` arm: like a keyword chip or a tool row it first asks the whole library —
   `apply_source(Source::All)` clears the rating, flag, label, tag, collection, search and edited
   dimensions, and the root, folder and remembered library search are cleared beside it — before
   setting `kind_filter` to the row's kind and landing on `View::Library`. The heading is a new
   catalogue key, translated in all six catalogues. The red test
   `the_phones_albums_page_lists_media_types_and_opens_one` first read no `Media Types` in the page
   tree; it now builds a disposable library of two JPEGs, one `.NEF` and one `.MP4`, reads
   `Photos, 2`, `RAW, 1` and `Videos, 1`, taps each row in turn and checks `kind_filter`, the
   engine's one-kind page and the grid's cells (the other kinds absent).
   Gates this tick: the red-then-green test above (the section removed, the page tree falls back to
   `Tools`), `cargo fmt --all -- --check`, the full `cargo xtask ci` (workspace clippy with
   `-D warnings`, the workspace tests, a11y and the docs checks) exit 0, `cargo xtask snapshot`
   exit 0, and `cargo xtask mobile ios` and `ANDROID_HOME=~/Library/Android/sdk cargo xtask mobile
   android` each exit 0. Not run: `cargo xtask screenshots` (the opt-in GPU baselines) and a real
   iPhone interaction pass; Xcode 27.2 and the booted iPhone 17 simulator are present, but a
   simulator screenshot is not an interaction test.
   **Still gaps, by the audit:** People & Places paints its `Places` row only and no `People` row
   (2026-12-03), the create/upload
   /auto-upload menu is unported, the `Recents` row uses the app's capture-time order rather than the
   handoff's server `exif_date` param, and every section reads the local catalog because the phone's
   server client is M8 work. Next: the people page, which needs face groups the engine does not have
   (per the M0 audit); the server client follows its M8 transport work.
- **Progress (2026-11-30, M2's viewer): the top strip names the date and the place under the
  position.** The audit is `ios-app/app/viewer.tsx`: `viewerChromeLabels` (178–226) builds the
  pill, `placeById`'s effect (929–960) asks the Mac's `api.reverseGeocode` for a GPS fix and joins
  `[place.title, place.subtitle.split(',')[0]]` with ` - `, and the pill (1425–1457) is a
  `Pressable` that calls `openInfo`. Its rule, exactly: today and yesterday are
  `Today {time}` / `Yesterday {time}`; two to six days old is the long weekday and the time;
  older is the long date; a place is the first line and the relative stamp the second, and without
  a place the pill is the short date over the time. The phone's viewer now paints that line under
  `{position} of {total}` in `photo_top_strip` (`crates/ui/src/shell.rs`), through
  `phone_viewer_caption`: a photo with a place and a capture time reads `{place} · {stamp}`, a
  place alone reads `{place}`, a time alone reads `format::date_time`, and neither paints
  nothing. The stamp is `Today`/`Yesterday` through `crate::i18n::fmt` over the new
  `format::time`, otherwise the localised short date. The place comes from the library's own
  offline gazetteer (`engine.places_file` → `state.places_names.for_file` →
  `places::place_label`), not a network lookup, so a photo whose GPS the file does not name falls
  back to its date. `format::time_in` and two new catalogue keys (`Today {time}`,
  `Yesterday {time}`) have rows in all six catalogues. Tests:
  `the_viewers_caption_is_the_handoffs_date_and_place_line` pins a wall clock and exercises the
  today, yesterday, older, future, place-only and empty cases;
  `the_phones_viewer_strips_fade_and_a_thumb_pages` pins `IMG_0001.jpg`'s capture time, reads
  `2026-11-21 14:32` under `1 of 3`, and checks it leaves with the strips.
  **Still gaps at that tick:** the handoff's pill is tappable to Info and this line was a label
  (Info stayed under `More`; slice ten closes that); the 2–6-day window prints the date, not a weekday, because the six
  catalogues have no weekday names; the no-place fallback is one line (`2026-11-21 14:32`) rather
  than short date over time; the clock is the app's 24-hour one, not the phone's locale; a photo
  with neither date nor place paints no line rather than the handoff's `Photo`; and "today" is a
  UTC day, like every other date in the shell. Gates this tick: the two new tests (the strip one was
  also run red with the caption disabled, and failed on the missing date), 339 `sortlens-ui` tests,
  `cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask deny`, `cargo xtask mobile` (both targets),
  `cargo xtask docs` and `cargo xtask a11y` each exit 0. The opt-in `cargo xtask screenshots` was run
  and failed: with `CRAFT_FONTS_DIR` unset the painter falls back to system fonts, 25 of its 30 scenes
  (including ones this slice does not touch) differed from the committed frames, and one scene
  panicked in epaint's font code; its `.new.png`/`.diff.png` output is not committed. The People &
  Places audit (`people.tsx`, `login.tsx`) is recorded in M0 this tick: the people list is server-only
  and the engine has no faces, and login is a username/password gate over the handoff's plaintext
  server, so both wait on M8; the viewer's remaining polish is weekday names and the grid's
  drag-to-extend selection.
- **Progress (2026-11-30, M2's viewer): the date line is the handoff's Info pill.**
  Slice ten of decision 6. `photo_top_strip` in `crates/ui/src/shell.rs` now gives the caption line
  `Sense::click` and a `Role::Button` name — the same words, so no new literal — and a tap sets
  `photo_info_open`, closes the overflow and stands the strip down, the same transition the
  overflow's `Info` row makes. The reference is `ios-app/app/viewer.tsx` 1425–1457, where the label
  sits inside a `Pressable` whose `onPress` is `openInfo`. The red test
  `tapping_the_viewers_date_line_opens_the_info_sheet` failed first because the line published only a
  `Role::Label` value, so `spoken_node` could not reach it by name; it now finds the button at the
  date's words, taps it, and reads the sheet's `Facts`, `Keywords` and `Histogram` with
  `View::Detail` and the same selected frame still behind them. The M0 audit of `people.tsx` and
  `login.tsx` is recorded above. Gates: this test red then green, `cargo fmt --all --check`,
  `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, the full `cargo xtask ci`,
  `cargo xtask snapshot`, `cargo xtask deny`, and `cargo xtask mobile` for both targets, all exit 0
  (the simulator is present: Xcode 27.2 and a booted iPhone 17 on iOS 27.0). Not run:
  `cargo xtask screenshots` (opt-in GPU baselines, the known font-gap failure on this Mac) and a
  real-device interaction pass, since a simulator screenshot is not one. Next: weekday names in the
  2–6-day window, which needs a weekday row in all six catalogues; then the grid's drag-to-extend
  selection; People, login and the server client wait on M8.
- **Progress (2026-11-30, M2's viewer): the two-to-six-day window names the weekday.**
  Slice eleven of decision 6, and the last viewer difference the caption recorded. `phone_stamp` in
  `crates/ui/src/shell.rs` now matches the handoff's `viewerChromeLabels` window exactly: two to six
  days old reads `{weekday} {time}` through `crate::i18n::fmt`, today and yesterday keep their
  templates, and older or future dates keep the localised date. `weekday_name` turns the epoch's UTC
  day number into the long weekday (1970-01-01 was a Thursday), so the words are catalogue rows
  rather than an English table. Seven weekday rows — `Sunday` … `Saturday` — and the
  `{weekday} {time}` template joined all six catalogues (48 rows in all). The red test
  `the_viewers_caption_is_the_handoffs_date_and_place_line` read `Brighton · 2026-11-18` where the
  handoff says `Wednesday 10:00`; it now also pins two days back (`Tuesday 10:00`), the seven-day
  edge (`2026-11-14`), the future date, and the Japanese catalogue's `水曜日 10:00` so a missing
  translation cannot hide behind English. The new
  `every_weekday_is_named_in_every_catalogue` was red first (`ar names no Sunday`) and now checks
  all seven names plus the template in each of the six catalogues. **Still a difference:** the
  handoff reverse-geocodes through its Mac server; this build reads the local gazetteer, and "today"
  is a UTC day. Gates this tick: the two tests red then green, `cargo fmt --all -- --check`,
  `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, the full `cargo xtask ci`,
  `cargo xtask snapshot`, `cargo xtask deny` and `cargo xtask mobile` (both targets), all exit 0.
  Not run: `cargo xtask screenshots` (the known font-gap failure) and a real-device interaction
  pass, since a simulator screenshot is not one. Next: the grid's drag-to-extend selection, then the
  selection's overflow menu; People, login and the server client wait on M8.
- **Progress (2026-11-30, M2's grid selection): a held finger paints the run to the cell under it.**
  The half of decision 6's (7) that the last selection entry left open. `PhoneDrag` in
  `crates/ui/src/shell.rs` records the anchor, the run as it stood and whether the pressed cell was
  already in it; `phone_press` arms it at the handoff's 220 ms outside the mode and
  `SELECT_ACTIVATE_IN_MODE_MS = 120 ms` inside it, and `phone_drag_update` repaints the range on
  every new cell through `phone_paint_range` — added to the baseline or removed from it, in the
  grid's own order, and the mode leaves when the run empties, as `grid.tsx`'s `onDragSelect` does.
  The grid's scroll view stops drag-scrolling while a paint is in flight, so a finger cannot scroll
  and select at once. The red test `the_phones_grid_paints_a_range_with_a_held_drag` failed at
  `the drag paints the held run` (`[PhotoId(1)]` against `[PhotoId(1), PhotoId(2), PhotoId(3)]`);
  it now holds, moves across two cells, then holds a ticked cell in the mode and rubs two off,
  reading `3 selected` then `1 selected` from the bar without opening the viewer. The M0
  `TimelineGallery` drag audit is recorded above. Gates: the four grid-selection tests and the full
  342 `sortlens-ui` tests, `cargo fmt --all --check`, `cargo clippy -p sortlens-ui --all-targets
  -- -D warnings`, the full `cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask deny` and
  `cargo xtask mobile` (both targets, after `ANDROID_HOME` was pointed at the installed SDK; the
  first run failed because the NDK's `aarch64-linux-android-clang` was not on `PATH`), all exit 0.
  Xcode 27.2 and the booted iPhone 17 simulator were present, and `cargo xtask ios sim` built,
  installed and launched pid 30866 (`foreground`). Not run: a real-device or simulated
  long-press-drag interaction pass, and `cargo xtask screenshots` (the known unset
  `CRAFT_FONTS_DIR` font-gap failure). **Still open:** the handoff's edge auto-scroll (88-point
  zones, 10→120 px/frame over 1.6 s), its pinch ladder, and the selection's overflow menu. Next:
  the selection's overflow menu, then edge auto-scroll.
- **Progress (2026-11-30, M2's grid selection): the run's ellipsis opens its own page.**
  The overflow half of decision 6's (7). `PhoneSelectionPage` in `crates/ui/src/shell.rs` is the
  handoff's action sheet (`showPhotoSelectionMenu` in
  `ios-app/src/utils/photoSelectionMenu.ts`): the selection bar grows the handoff's three-dot
  ellipsis (named `More`) on its trailing edge, and a tap opens a page titled with the run's count.
  Its rows are the ones the local engine can back: `Favorite`/`Unfavorite` is the handoff's own
  five-star rating (5 unless every selected frame is already at 5, then 0), `Add to Collection`
  lists the library's collections and adds the run through `Engine::add_to_collection`, `Restore`
  appears in the Rejects scope and clears the flag and leaves the run as `restoreSelected` does,
  and `Cancel` closes the page. Escape and the host's back unwind Collections → Actions → closed
  before the run itself. `Share` and `Delete` are absent rather than faked: the bar's `Export…`
  writes a copy, and no local affordance deletes arbitrary photographs outside a cull batch's
  Trash receipt. Two catalogue rows (`Favorite`, `Unfavorite`) joined all six TSVs. Tests: the red
  run failed at `left: None, right: Some(Actions)` because the page's post-paint assignment
  dropped an untouched page; the first full-suite run then caught the new back handling consuming
  the viewer's `system_back` before the viewer saw it, and both are fixed.
  `the_phones_selection_overflow_favorites_the_run_and_adds_it_to_a_collection` opens the page
  from the bar, rates both frames 5, reopens it to read `Unfavorite`, proves Escape closes the page
  but keeps the run, passes the empty picker, creates `Keepers` and adds both frames, and
  `the_phones_selection_overflow_restores_the_rejects_scope` restores two rejected frames and
  leaves the mode. **Still open:** the handoff's edge auto-scroll (88-point zones, 10→120 px/frame
  over 1.6 s) and its pinch ladder. Next: edge auto-scroll. Gates this tick: the two tests red then
  green, all 344 `sortlens-ui` tests, `cargo fmt --all -- --check`, `cargo clippy -p sortlens-ui
  --all-targets -- -D warnings`, the full `cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask
  a11y`, `cargo xtask docs` and `cargo xtask mobile` (both phone targets, with `ANDROID_HOME`
  pointed at the installed SDK), all exit 0. `cargo xtask deny` could not run: `cargo-deny` is not
  installed on this Mac (`xtask: cargo-deny is not installed; run: cargo install cargo-deny
  --locked`), so that check is unverified this tick. Not run: `cargo xtask screenshots` (the known
  unset-`CRAFT_FONTS_DIR` font-gap failure) and a real-device interaction pass, since a simulator
  screenshot is not one.
- **Progress (2026-11-30, M2's grid selection): a run keeps growing while the finger rests at the grid's edge.**
  The second half the last selection entry named. `phone_edge_scroll` in `crates/ui/src/shell.rs`
  takes the handoff's `ensureEdgeScroll`/`tickEdgeScroll` (`TimelineGallery.tsx` 672–729): both grid
  layouts now record `phone_viewport` and `phone_scroll` (offset and largest offset) from the scroll
  area's own output, and a held drag inside `PHONE_EDGE_ZONE = 88` points of either end asks for the
  next offset. `phone_edge_speed` is `edgeScrollSpeed`'s `(10 + 110 * t²) * (0.35 + 0.65 * depth)`,
  with `t` the hold over `PHONE_EDGE_ACCEL_SECONDS = 1.6` and `depth` the distance past the band over
  88; the figure is points per 60 Hz frame, so it is scaled by the frame's `stable_dt` (capped at
  0.1 s) and clamped to the content. egui's scroll area only moves as it paints, so the offset goes
  to the next frame through `ScrollArea::vertical_scroll_offset` and a repaint is asked for only
  while the grid can still move; leaving the band resets the ramp (`PhoneDrag.edge_since`), and the
  lift clears the pending offset. A real bug surfaced on the way: the desktop marquee read the held
  drag's press origin as a background press once the grid had scrolled out from under it, replacing
  the run with the two cells its band touched (`[PhotoId(25), PhotoId(27)]` at 1.8 s of the new
  test); `marquee` now stands down while a phone drag is in flight.
  `the_phones_grid_scrolls_past_its_edge_on_a_held_drag` was red first at "the run grows past the
  screen: 5 from 5": a 40-photo square grid holds `IMG_0001.jpg`, moves to the bottom band (5 reached
  without scrolling), then rests for 16 frames and reads `ids[20]` in the run with the offset moved;
  the lift freezes the offset two frames later and the grid stays where it scrolled. The pure
  `the_phones_edge_scroll_follows_the_handoffs_ramp` holds the arithmetic (3.5 at the inner edge and
  at rest, 6.75 at half depth, 37.5 at half the hold, 120 at the outer edge after 1.6 s, and both
  ends clamped). Gates this tick: all 346 `sortlens-ui` tests, `cargo fmt --all --check`, `cargo
  clippy -p sortlens-ui --all-targets -- -D warnings`, the full `cargo xtask ci`, `cargo xtask
  snapshot`, `cargo xtask deny` and `cargo xtask mobile` (both phone targets, with
  `ANDROID_HOME` pointed at the installed SDK), all exit 0. Not run: `cargo xtask
  screenshots` (the known unset-`CRAFT_FONTS_DIR` font-gap failure) and a real-device or simulated
  held-finger pass. **Still open:** the timeline's live rubber-band scale and its position scrubber,
  and the rest of M4. Next: the four levels, then those two.
- **Progress (2026-11-30, M4's zoom ladder, the pinch half): a pinch steps the phone grid one column
  at a time.** The half of the last M4 entry's next step that needs no new translations. The audit of
  `ios-app/src/components/TimelineGallery.tsx` (786–813, 841–865), `utils/gridViewPrefs.ts` and
  `components/PhotoGrid.tsx` (sections, 352–470) is evidence, not a build: the handoff arms one step per
  gesture (`commitZoomFromScale`: `scale > 1.12` → `zoomInColumns`, `scale < 0.88` → `zoomOutColumns`),
  clamps its live scale to `[0.78, 1.28]`, cancels drag-select on a pinch, and offers no pinch inside
  selection mode. `crates/ui/src/shell.rs` now carries `PHONE_GRID_STEPS = [6, 5, 4, 3, 2]`,
  `PHONE_GRID_COLUMNS = 3` (the handoff's default), `phone_grid_step`, `phone_pinch_columns` and
  `phone_pinch_gesture`, driven by egui's `multi_touch` — the same input the viewer's zoom uses. The
  gesture accumulates its scale while the fingers are down and commits at most one step when they lift, so
  one gesture is one step and the ends do not wrap. `UiState::phone_columns` (a step, or `None` for the
  width's own answer) is read by `phone_cell` in both layouts: `square_grid` paints exactly that many
  cells a row, and `justified_grid` uses the same number as its target row height, so the step is visible
  in the phone's default layout rather than a no-op. The density glyph clears a pinch's count, because a
  density chosen after a pinch must still change the grid. `apps/sortlens-mobile/src/prefs.rs` keeps the
  count under `library.columns` (`remember_columns` on the frame that changed it, the search recents'
  rule) and `PhonePrefs::apply` refuses a count that is not a step, so a file from another build opens at
  the width's answer. Red first: `a_pinch_walks_the_handoffs_column_ladder_one_step` failed at "six is the
  dense end of the ladder" with `Some(5)` against `None` — the test had the ladder's direction wrong, not
  the code — and after that was corrected the paint and gesture tests were red at
  `a_chosen_column_count_paints_the_phone_grid_at_that_step` ("the width's own answer is three": `Some(2)`)
  and `a_two_finger_pinch_steps_the_phones_grid` (`None` against `Some(3)`). A real bug surfaced on the way:
  the commit anchored the ladder at the handoff's default three instead of at what the grid was painting, so a
  pinch together on a comfortable phone read two steps out (`Some(4)` where the design says three); the
  handler now takes the frame's own painted count. Gates this tick: all 349 `sortlens-ui` unit tests, all 75
  `sortlens-mobile` tests (including the new `a_pinched_grid_remembers_its_columns`), `cargo fmt --all
  --check`, `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, `cargo xtask ci`, `cargo xtask
  snapshot`, `cargo xtask docs`, `cargo xtask a11y` and `cargo xtask mobile` (both phone targets).
  `cargo xtask deny` reports `cargo-deny` as not installed on this machine — the same environment
  gap as earlier ticks, and this slice changes no dependency or lockfile. Not run: `cargo xtask screenshots` (the known unset-`CRAFT_FONTS_DIR` font-gap failure)
  and a real-device pinch pass, which a simulator screenshot does not substitute for. **Still open:** the
  handoff's four zoom levels (sectioned date buckets), its live rubber-band scale under the fingers, its
  scroll re-anchor to the photo under the pinch, and the position scrubber. Next: the four levels, one per
  test, after the twelve month names join the six catalogues.
- **Progress (2026-11-30, M4's zoom ladder, the four levels): the phone's Library offers the handoff's
  Years/Months/Days/All Photos, and the dated levels head the lattice with their buckets.** The audit of
  `ios-app/src/utils/grouping.ts` (`ZoomLevel`, `groupImages` 56–102, `formatMonthTitle`,
  `formatDayTitle`), `components/ZoomBar.tsx`'s four chips, `defaultZoomLevel = 'all'` and
  `components/PhotoGrid.tsx`'s 36-point section heading with its `<n> item(s)` subtitle is the evidence.
  `crates/ui/src/shell.rs` now carries `PhoneZoom` (`Years`, `Months`, `Days`, `All`; `All` is
  the default), the four-chip `phone_zoom_bar` over the phone Library above the filter strip, and
  `PhoneSections`/`phone_date_sections`: the filtered library is paged once per change of filter, sort,
  level, count or column geometry, and `Photo.captured.or(modified)` is bucketed by civil year (`2026`),
  month (`2026-11`, headed `November 2026`) or day (`2026-11-30`, headed `Monday, November 30, 2026`),
  newest first with undated photographs in a final `Unknown` bucket. `phone_section_grid` paints a
  36-point heading per bucket — the date at the reading start, `1 item`/`2 items` at the far end — then
  the ordinary lattice; `All` still paints the flat grid the app has always opened on. The level is
  session state, as the handoff's `useState` is; the pinch and the held range drag only move the lattice
  at `All`, matching `TimelineGallery.tsx`'s `zoomLevel === 'all'` guards. The six catalogues gained
  `Years`, `Days`, `Unknown`, `{n} item`, `{n} items`, `{month} {year}` and
  `{weekday}, {month} {day}, {year}` (Arabic's day title puts the day before the month and uses its own
  comma). Red first: `the_phones_zoom_bar_sections_the_library_by_year_month_and_day` failed at
  "three cells on one row" with `[2, 1]` because the comfortable density paints two cells, not three —
  the test's geometry assumption, not the sections — and it now pins three columns, so the row counts say
  what each level buckets rather than what the density happens to be. The whole suite then caught the
  page-modal test's covered tap landing on the settings page's language radios now that the chip row
  moved the grid's cells down, which is the page working rather than the shell leaking; that test pins
  English before its closing frame. Tests:
  `the_phones_date_sections_follow_the_handoffs_buckets` (year/month/day keys and descending order,
  undated last, input order inside a bucket, both titles and both counts) and the paint test above (all
  four chips reachable by name, `All` flat, each level's heading and count painted, the day buckets' 2+1
  cells, and back to `All`). Gates this tick: all 351 `sortlens-ui` unit tests, `cargo fmt --all
  --check`, `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, `cargo xtask ci`,
  `cargo xtask snapshot`, `cargo xtask a11y`, `cargo xtask docs` and `cargo xtask mobile` (both
  phone targets), all exit 0 (`cargo xtask deny` now runs here: advisories, bans, licenses and
  sources all ok; this slice changes no dependency or lockfile). Not run:
  `cargo xtask screenshots` (the known unset-`CRAFT_FONTS_DIR` font-gap failure) and a real-device
  pass, which a simulator screenshot does not substitute for. **Still open in M4:** the handoff's live
  rubber-band scale under the fingers and its scroll re-anchor to the photo under the pinch — both
  landed in the next entry (2026-11-30, the rubber band and its re-anchor).
- **Progress (2026-11-30, M4's position scrubber): the phone's Library has the handoff's right-edge track,
  its position count and its date.** The last of M4's three named phone gaps (the four levels and the pinch
  ladder landed earlier the same day) and the one the handoff's `TimelineScrubber.tsx` audit above fixes.
  `crates/ui/src/shell.rs` now carries the audit's figures as `PHONE_SCRUB_THUMB_HEIGHT = 36`,
  `PHONE_SCRUB_HIDE_SECONDS = 1.1`, `PHONE_SCRUB_HIT_WIDTH = 22`, `PHONE_SCRUB_TRACK_WIDTH = 2`,
  `PHONE_SCRUB_THUMB_WIDTH = 6`, `PHONE_SCRUB_INSET = 18` and `PHONE_SCRUB_MIN_SCROLL = 24`;
  `PhoneScrubGeometry`/`phone_scrub_geometry` put the 2-point track two points in from the grid's right
  edge with a 16-point edge-label line above and below it and the 22-point finger strip over it;
  `phone_scrub_fraction` reads a finger's y as the handoff's clamped `scrubAt` fraction, and
  `phone_scrub_thumb_top` keeps the whole 36-point thumb inside the track so both ends are reachable.
  `phone_scrubber` paints it in a foreground area over the grid: the track in the handoff's translucent
  blue (`rgba(0, 122, 255, 0.45)`), the thumb in the theme's accent, the `1,234 / 5,678` count at 15
  points with the position date at 12 under it, the two month titles at 12 at the strip's ends, and a
  light-or-dark halo behind the text so a busy photograph under it cannot swallow the words. The track is
  revealed by movement — the same rule as the handoff's `notifyScroll(snapshot, reveal)` — and stays while
  the grid or a finger keeps moving; it hides 1.1 seconds after the last movement or the lift, and a hidden
  track publishes no widget at all, matching the handoff's `pointerEvents="none"`. A finger anywhere on
  the 22-point strip drives the grid: the fraction goes to the next paint as `phone_scrub_to`, which
  `square_grid`, `justified_grid` and `phone_section_grid` each take unconditionally (the older
  `phone_scroll_to` only spoke while a selection drag was in flight, and a scrub is not one), so the rows
  under a still finger change at once. Every paint records `phone_top_index`/`phone_top_date` from the
  first photograph the viewport actually shows — skipping a section heading — and `PhoneSection` and
  `JustifiedRow` gained a `start` so that count is the filter-wide position, never the page's own offset;
  no OFFSET paging runs per frame, so a fifty-thousand-photo library pays one page per paint, as it
  already did. The edge labels are `phone_scrub_ends`: the months of the first and last photograph in the
  grid's own sort (the handoff's `months[0].title`/`months[last].title`; reading the ends rather than
  the oldest section's anchor is what keeps a year-level bottom label at March 2019 instead of the
  December 2019 its oldest bucket begins at), cached under `(total, sort, zoom, filter)` rather than
  re-paged each frame. `phone_position_date` is the handoff's `timelinePositionDate` over UTC day
  arithmetic: `Today`, `Yesterday`, `{month} {day}` inside the same civil year, `{month} {day}, {year}`
  otherwise, and `Unknown` when the file has no date. The handoff compares local calendar days; the
  phone's headings and viewer stamps already use this UTC civil clock, so a photograph taken near
  local midnight can read one day differently — recorded here rather than hidden. The strip is absent
  while a selection run is up and while search results are showing, because a press in that band belongs
  to the run's edge scroll or to the results grid, not to a scrub. Four catalogue rows joined all six TSVs (`Today`, `Yesterday`,
  `{month} {day}, {year}` and `Photo {count}, {date}`; `{month} {day}` already existed and is reused,
  and the first attempt's duplicate row was caught by `catalogs_load_and_routed_keys_have_rows`). The
  track is an AccessKit `Slider` named `Photo {count}, {date}`, not a painted-only label. Honest
  differences from the handoff: it prints the abbreviated month (`Mar 4`) and the catalogues carry only the
  long month names the section headings use, so the phone prints `March 4`; its count is bold and this build
  has no bold painter family, so the caption is 15-point regular; and the slider publishes its name but no
  numeric value or min/max yet. Tests: `the_phones_scrubber_is_the_handoffs_thirty_six_point_track` pins the
  widths and insets, the three fractions, both thumb ends and the five date forms at a fixed 2026-11-30, and
  `the_phones_scrubber_pages_the_grid_and_hides_its_track` drives a forty-photo grid whose first twenty
  capture 2020-11-18 and whose last twenty capture 2019-03-04: a still frame paints no track, a wheel
  reveals the 2020/2019 edge labels and a count/date matching the recorded top photograph, the named slider
  is in the tree, a drag down the strip reaches the grid's last offset, the lift clears the scrub, and two
  seconds later the labels and caption are gone. Red first: the paint test's first run failed at "the bottom
  of the track is the grid's end: 1627.8452 of 1631" because the test's finger stopped one point inside
  the track, where the handoff's fraction is 0.9986 and not 1 — the test's tolerance was the defect, not
  the code — and it now drags past the end, where the clamp gives exactly 1, and pins the final offset.
  **Progress (2026-12-12, the track's hide is a frame):** the deadline was a timestamp with no frame
  behind it, so once the grid's glide stopped the host slept and the track, caption and edge labels stayed
  until the next touch (reviewer issue #3). `phone_scrub_hide_at` now asks the host for the deadline's
  frame on every paint that has a deadline, and again when the lift restarts the countdown, the way the
  viewer chrome and the selection banner do. Test: `the_phones_scrubber_asks_for_the_frame_that_hides_it`,
  which reads the repaint requests a backend would see — red before the fix with "the last rest frame asks
  for the deadline +0.620 s later: []" — and pins that the frame past the deadline hides the track and
  asks for nothing after it.
  Gates this tick: all 353 `sortlens-ui` unit tests, `cargo fmt --all -- --check`, `cargo clippy -p
  sortlens-ui --all-targets -- -D warnings`, the full `cargo xtask ci`, `cargo xtask snapshot`,
  `cargo xtask deny` (advisories, bans, licenses and sources ok) and `cargo xtask mobile` (both phone
  targets), all exit 0. Not run: `cargo xtask screenshots` (the known unset-`CRAFT_FONTS_DIR` font-gap
  failure) and a real-device scrub pass, which a simulator screenshot does not substitute for. Still
  open in this slice: the slider's numeric AccessKit value and range, and an on-device pass over the
  scrubber, the four levels and the pinch.

  **Progress (2026-12-12, the fixer loop closes #3's red checks on PR #19).** No interface changed; this
  note records the run-level gates the scrubber fix was blocked behind. `deny` was red on `main` and on
  #19 because `serde`, `serde_core` and `serde_derive` 1.0.229 are yanked (`error[yanked]`); the lockfile
  now pins 1.0.230, and `deny.toml` is untouched. `screenshots` was red because the `lavapipe` set had no
  frames for the four Settings scenes CI paints; they were adopted from run 48925987405's own paint
  (`SORTLENS_SNAPSHOT_SET=lavapipe cargo xtask screenshots --adopt .ci-shots`) and opened: the old
  `settings-short-*` frames drew tofu boxes for the Japanese, Korean, Han and Vietnamese rows, and the
  adopted ones draw them. A phone scrub pass on a real device is still open, as above.
- **Progress (2026-11-30, M4's live pinch rubber band and its re-anchor): a pinch now stretches the
  phone's grid under the fingers and keeps the photograph it started on at the top.** The last M4
  implementation gap named in the two entries above, taken from the same audit of
  `ios-app/src/components/TimelineGallery.tsx`: the handoff clamps `liveScale` into `[0.78, 1.28]`
  on every update (789–805), puts `transform: [{ scale: liveScale }]` on the list (867–869), freezes
  the top visible photograph in `visibleGlobalIndexRef` and re-scrolls by it after a column change
  with `scrollOffsetForGlobalIndex` (292–300, 427–450), and finishes with
  `withSpring(1, { damping: 18, stiffness: 220 })` (801–804). `crates/ui/src/shell.rs` now carries
  `PHONE_PINCH_MIN_SCALE = 0.78`, `PHONE_PINCH_MAX_SCALE = 1.28` and
  `PHONE_PINCH_RELEASE_SECONDS = 0.35`, the pure `phone_pinch_scale` (clamp, broken reading = no
  pinch) and `phone_pinch_release_scale` (cubic ease to 1, no overshoot), the state
  `UiState::phone_pinch_release` (the scale and egui time of the lift) and
  `UiState::phone_anchor_to` (the one-based photograph to keep at the top), and `phone_live_scale`,
  which reports the live clamp while the fingers are down and the ease after the lift, clearing the
  release when it is spent. `phone_rubber_paint` takes the range of shapes the grid paints in one
  layer, transforms each `ClippedShape` about the field's centre with
  `egui::emath::TSTransform::new(centre * (1 - scale), scale)` and intersects every clip back with
  the field — `Ui::with_visual_transform` does the same except that it grows the clip rectangle with
  the scale, which would let a magnified grid paint over the bar. `grid()` paints the flat lattice
  through it and requests a repaint while the ease runs; the grouped levels are not pinched, as the
  handoff's `zoomLevel === 'all'` guards, and a restore left over when the phone leaves `All` is
  dropped. `phone_pinch_gesture` starts `phone_pinch_release` when the fingers lift and, only when a
  step commits, sets `phone_anchor_to` from `phone_top_index`. `square_grid` turns the photograph
  into `phone_square_anchor` (its row at the new column count times the row stride) and
  `justified_grid` asks the cached `JustifiedPlan::anchor_offset` for the packed row's top; both
  apply the anchor before the scrubber's offset, so a scrub in flight still wins. The same tick
  found and fixed a pre-existing stride bug: `ScrollArea::show_rows` adds the caller's
  `item_spacing.y` to the row height it is handed, while `square_grid` paints its rows with that
  spacing zeroed and the gap counted inside `row_height`, so the scroll area's model ran 3 points
  longer per row than the paint and reported a window one row early (a scrub to row six reported
  photograph 11, not 13, and the content ended short). Zeroing the spacing before `show_rows` as
  well makes the scroll's stride and the paint's pitch agree; the re-anchor test is what exposed it
  (the first run landed on photograph 7 at three across). Tests:
  `the_pinch_rubber_band_is_the_handoffs_clamped_scale` pins both ends of the clamp, the broken
  reading, the release's start, its end at 350 ms, that it never overshoots, and that a lapse before
  the lift holds; `a_pinch_rubber_bands_the_phones_grid_under_the_fingers` drives a 100 → 95 point
  pinch on six photographs at fixed times and finds the cell's own square fill painted at 0.95 of its
  size, asserts the wobble between the 0.88/1.12 thresholds commits no column, then finds the lift at
  the pinched size, the grid at the ease's value 50 ms later and its own size after the ease is
  spent; `a_pinch_keeps_the_photograph_under_it_at_the_top` scrolls a sixty-photograph grid to row
  six (photograph 13), pinches 100 → 80 so the grid steps two to three across, and requires
  photograph 13 to still be painted in the first row with the top position still 13. Red first, both
  halves: with the transform bypassed the rubber-band test failed at "the grid is painted at the
  pinch's live scale 0.95, not its own size", and with the anchor assignment removed the re-anchor
  test's top position jumped from 13 to 25 (the old pixel offset read at the new stride, the defect
  this slice exists to remove). Honest differences from the handoff: the release is a 350 ms cubic
  ease rather than the spring with `damping: 18, stiffness: 220`, so it settles without the spring's
  slight overshoot; and the scale is applied to the painted shapes at paint time, so the cells' hit
  rectangles keep their layout positions during the ease, where a CSS transform would move the
  browser's hit testing with the picture. Neither changes the resting grid. Gates this tick: all 356
  `sortlens-ui` unit tests, `cargo fmt --all -- --check`, `cargo clippy -p sortlens-ui --all-targets
  -- -D warnings`, the full `cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask a11y`,
  `cargo xtask docs` and `cargo xtask mobile` (both phone targets), all exit 0. `cargo xtask deny`
  is the one gate that did not run: it reports `cargo-deny` as not installed on this machine — the
  same environment gap an earlier tick recorded — and this slice changes no dependency or lockfile
  (`Cargo.lock` is untouched). Not run: `cargo xtask screenshots` (the known unset-`CRAFT_FONTS_DIR` font-gap
  failure) and a real-device pinch pass, which a simulator screenshot does not substitute for.
  **M4's implementation is now complete** (four levels, pinch ladder, scrubber, live rubber band and
  re-anchor); what remains is the on-device M4 pass over the grid, the levels, the pinch and the
  scrubber. **M6's review session landed 2026-11-30** (the M6 progress below): the destructive Apply
  asks its own question and a restored session reopens on its saved frame. **M6's stats half landed
  2026-11-30** (the progress below): the Stats page counts review progress from the catalog's own
  rating/flag/label state, with the skipped share left out because skipping writes nothing. Next: the
  on-device M4/M6 pass, then M7's map; the server client and its login/People screens follow M8.
- **Progress (2026-12-03, M4's offline-folder banner stands above the phone's zoom bar): the phone names
  the folders on a volume that is gone instead of leaving a person to count the missing cells.** The finding
  is read from the handoff, not inferred: `ios-app/app/(tabs)/index.tsx` paints, inside the Library tab's own
  zoom wrap and above its `ZoomBar` (418-432), a `styles.offlineBanner` row only while
  `offlineFolderCount > 0` (419): an `Ionicons` `cloud-offline-outline` at 18 points in `textSecondary`
  (421), then `{n} folder{s} offline — some photos may not load` at 13 points (422-424), with the row's
  12/10 padding, an 8-point gap, a 10-point radius, a hairline border and the surface fill (563-574). The
  pushed `/grid` route paints no banner — only the tab does. The phone had the sidebar's `· away` count and
  each missing cell's badge but no line over the grid. `crates/ui/src/shell.rs` now has
  `phone_offline_folders` (counts `mounted == Some(false)` and never `None`, the same evidence rule
  `folder_row_count` keeps), `phone_offline_sentence` (one and several through two catalogue rows and
  `format_count`, so an Arabic line carries Arabic-Indic digits), `phone_library_is_whole` (the phone's
  `View::Library` with no root, collection, memory, search or viewer), and `phone_offline_banner` (the
  18-point glyph named `Offline folders` for AccessKit and the sentence a `Label` of its own words).
  `canvas` paints it after the header and before `phone_zoom_bar`, and paints nothing at a count of zero.
  `assets/icons/cloud-off.svg` joins the stroke set as `Icon::CloudOff` (`ALL` is 47), and the three rows —
  `{n} folder offline — some photos may not load`, its plural, and `Offline folders` — joined all six
  catalogues. Red first: the new test failed to compile on the absent helpers; once they existed its glyph
  assertion failed with `the cloud-off glyph is eighteen points: []`, because the banner painted alone had
  no loader installed (the same first-frame trap the Welcome glyph test records), and with
  `crate::icons::install` it reads the glyph, the sentence and their 8-point gap. Tests:
  `the_phones_library_banner_names_the_folders_whose_volumes_went_away` pins the decision
  (`Some(false)`, `Some(true)` and `None`), both sentences, the 18-point picture, the gap, the silent zero
  and every guard, then paints the real phone library and requires no line; the existing
  `the_enum_the_catalog_and_the_folder_name_the_same_icons` and `every_icon_rasterises_to_something_visible`
  cover the new glyph. The positive engine branch stays unreachable on this machine — a fixture root is a
  real folder on a mounted volume — so the decision and the paint are tested directly and the call site is
  read, the same precedent as the sidebar's `· away` test. There is no Maestro flow: a simulator has no
  volume to make absent. On iOS every root lives under `/`, which is always mounted, so the line is real on
  Android removable storage (and any host that reports a root's mount gone) and dormant on this iOS build —
  recorded rather than papered over. Gates this tick: all 403 `sortlens-ui` unit tests, `cargo clippy -p
  sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full `cargo xtask ci`,
  `cargo xtask snapshot`, `cargo xtask a11y`, `cargo xtask docs`, `cargo xtask mobile` for both phone
  targets and `cargo xtask deny`, all exit 0. Not run: `cargo xtask screenshots` (the known unset
  `CRAFT_FONTS_DIR` font-gap failure) and an on-device pass (both physical iPhones report `unavailable`).
  Next: M10's on-device acceptance when a phone is available; until then the phone-side restore path for a
  verified library backup.

- [ ] **M6 — Swipe culling and statistics.** Implement full-screen review, current/total, reference-backed gestures/buttons, keep/reject/skip, undo, session resume and a separate confirmation for any destructive apply. Compute Stats and review progress from actual source state, not demo numbers; define cross-device conflicts and pending writes. Verify undo/restart, interrupted sessions, denied permissions and multi-device conflict using disposable media.
  - **Progress (2026-11-30, M6's review session): the batch page asks before it moves a reject to the
    Trash, and a resumed review reopens where it stopped.** Decision 3 wants a destructive operation
    confirmed as itself. The batch page already carried the scope — counts, the rejects' bytes, the
    mode choice and the changed-on-disk warning — but its `Apply` called `cull_apply` on the first
    tap with `Move to the Trash` preselected, so one thumb took the files. `crates/ui/src/shell.rs`
    now gates that tap on `DeleteMode::moves_files` (the Trash mode **and** rejects to move, so
    `Tag only` and a Trash batch with no rejects still apply in one tap), paints
    `Move {n} reject(s) ({bytes}) to the Trash?` in the same page body, and applies only from that
    question's own `Move to the Trash` answer. `Cancel` steps back to the modes with the page and the
    staged session intact; the page's `Close` and Escape step back or close, never apply. The row is
    in all six catalogues. Session resume was already engine-backed (`cull-session.json` beside the
    catalog, restored by `Engine::open`); this tick pins the phone's half: a restored session opens
    `Cull` on `3 of 3` with its staged decisions, and Undo still walks back across the relaunch.
    `swipe.tsx` writes each decision immediately and has no Apply page, so the two-step is this
    repo's staging rule (decision 3), not a handoff screen. Tests:
    `only_a_batch_that_moves_files_asks_a_second_time` was red on a stub answering `false` for a
    Trash batch with two rejects; `the_phones_apply_asks_before_it_moves_a_reject_to_the_trash` taps
    `Apply` on the 402×874 page over a two-reject fixture and requires the question, both files and
    the staged session before `Cancel`, then the one-tap `Tag only`; and
    `a_phone_review_that_outlived_the_app_reopens_where_it_stopped` drops and reopens the engine.
    Gates this tick: `cargo fmt --all -- --check`, 359 `sortlens-ui` tests, `cargo clippy -p
    sortlens-ui --all-targets -- -D warnings`, the full `cargo xtask ci` (workspace tests and the
    layers/roots/assets/fonts/version/attribution/a11y/docs/templates/workflows checks),
    `cargo xtask snapshot`, `cargo xtask mobile ios` and `cargo xtask deny` — all exit 0. Not run:
    `cargo xtask mobile android` (this Mac's NDK still lacks `aarch64-linux-android-clang`, as earlier
    ticks found), `cargo xtask screenshots` (the known unset-`CRAFT_FONTS_DIR` font-gap failure), and a
    simulator/device pass: this slice is pinned in the `accesskit_update` tree the iOS host consumes.
    **Next: M6's stats from actual source state** — review progress and the Stats page read from the
    engine's catalog rather than demo values — then the on-device M4/M6 pass.
  - **Progress (2026-11-30, M6's stats): the Stats page counts review progress from the catalog.**
    The handoff's `stats.tsx` reads a `review_progress` row from the Mac server — a lifetime
    `total_reviewed` counter, `total_kept`/`total_rejected`/`total_skipped` and `total_favorited` —
    and the phone's Stats page had recorded that card as a gap because this repo keeps no decisions
    table. It keeps the decision itself: the rating, flag and colour label on each catalog `Photo`,
    with `Photo::is_reviewed` already the definition of "carries review state".
    `crates/insights/src/lib.rs` now folds a `ReviewProgress` (`total`, `reviewed`, `kept`,
    `rejected`, `rated`, `favourited`) in the same pass as `Stats`, so a photograph with a pick,
    five stars and a label counts once and the shares describe the grid instead of double-counting
    it; `crates/engine` re-exports the type, and `crates/ui/src/shell.rs`'s `phone_stats_page`
    paints the reference's `Review progress` card between `Highlights` and `Months`: the rounded
    percentage over `reviewed`, the `{reviewed} of {total} items` line, a kept-then-rejected bar
    over the reviewed count (the track under it is the reviewed remainder, so no segment claims a
    share the catalog cannot show), and the reference's four mini figures (Kept, Rejected, Favorited,
    Rated). An unjudged library paints the reference's `Start swiping to build review stats.`
    rather than four zeros. The five new rows are in all six catalogues. **The skipped share is the
    recorded gap**: a skip writes nothing, so a skipped frame is indistinguishable from an unreviewed
    one and the card paints no skipped segment; the lifetime-review counter, space freed, weekday and
    per-format sizes still have no source, and cross-device conflicts/pending writes wait on M8's
    transport. Tests: `review_progress_counts_each_judged_photo_once` folds a pick at five stars, a
    reject, a rated frame, a labelled frame and an untouched frame and requires four reviewed, not
    five; `the_phones_stats_page_counts_review_progress_from_the_catalog` was red on a page with no
    `Review progress` and now requires `75%`, `3 of 4 items` and the four figure words over a
    four-photo fixture with one pick, one reject and one five-star; the earlier
    `the_phones_stats_page_reads_the_library_as_cards` now also requires the empty sentence.
    Gates this tick: `cargo fmt --all -- --check`, the `sortlens-insights` and 360 `sortlens-ui`
    tests, the full `cargo xtask ci`, `cargo xtask snapshot` and `cargo xtask mobile ios` — all
    exit 0. `cargo xtask deny` could not run: `cargo-deny` is not installed on this host, so the
    dependency-policy check is unverified this tick (an environment gap, not a reported failure).
    Not run: `cargo xtask mobile android` (this Mac's NDK still lacks
    `aarch64-linux-android-clang`), `cargo xtask screenshots` (the known unset-`CRAFT_FONTS_DIR`
    font-gap failure), and a simulator/device pass — this card is pinned in the `accesskit_update`
    tree the iOS host consumes, and interaction tests do not substitute for the on-device pass.
    **Next: the on-device M4/M6 pass** over the grid, the four levels, the pinch, the scrubber and
    the review, then M7's map and M8's transport/credential storage.
- [ ] **M7 — Places.** Map photo clusters and counts, zoom/selection, map style/location controls and a useful offline/denied-location state. Use authorized, attributed map data; network tiles require consent. Never upload GPS data implicitly. Test clustering, selection, zoom and absence of GPS; verify safe areas and map controls on device.
  - **Progress (2026-11-30, M7's map canvas): the phone's Places page opens on the map, with one pin per place.**
    The audit above (`places.tsx`, the M0/M5 evidence) says the handoff draws its clusters as pins over
    `react-native-maps`; this phone had the same clusters as rows and no canvas. `crates/ui/src/shell.rs`
    now paints `phone_places_map` above those rows: the shipped Natural Earth land, lakes, borders, rivers
    and coastline through `places::paint_geography`, at the centre and zoom
    `sortlens_geo::coastline::bounds_centre`/`fit_zoom` choose for the places the page lists, under a hairline
    frame, with one disc per place at `places::pin_radius` carrying its count — a photograph without GPS gets
    no pin. Each pin is a 44-point `Sense::click` region named `Map pin: {place}, {n} photos` (the gazetteer's
    name or the coordinate label the row already gives it), opens or closes the same `phone_place` the row
    does and so lists the place's three-column thumbnails, and the page prints
    `sortlens_geo::land::CREDIT` under the canvas every frame. The canvas itself is named
    `Map of {n} photo(s) with a location, in {m} pin(s)…` for the accessibility tree. It is offline: no
    consent-gated OpenFreeMap tile is built or requested, so the test can assert the online credit is absent.
    Tests: `the_phones_places_map_pins_each_place_and_opens_one` first failed because the page's spoken tree
    held only the two rows, the count and the header; it now finds the canvas naming 3 photos in 2 pins, the
    Brighton pin (2 photos) and the Sydney coordinate pin (1 photo), the Natural Earth credit and no
    OpenFreeMap credit, then taps the Brighton pin through `middle` and reads its two thumbnails expanded. Gates: all 361
    `sortlens-ui` tests pass, `cargo fmt --all` is clean, and
    `cargo clippy -p sortlens-ui --all-targets -- -D warnings` is clean; the full `cargo xtask ci` was not
    run this tick.
    Still M7's: panning/zooming the canvas, the style menu and locate control, the consent-gated online tiles
    with their own credit, and the screen-space clustering the handoff runs as its camera moves. A real-device
    pass still needs the paired iPhone, which `xcrun devicectl list devices` reports `unavailable`; the booted
    iPhone 17 simulator is the only run available this tick.
  - **Progress (2026-11-30, M7's camera): the Places map pans under a finger, pinches deeper and fits again from Locate.**
    The handoff audit (`ios-app/app/places.tsx`) gives its `MapView` `scrollEnabled`, `zoomEnabled` and an
    `onRegionChangeComplete` that debounces clustering by 180 ms, and puts a glass stack in the top-right
    corner: the Map/Satellite/Hybrid style menu over a locate button whose `goHomeRegion` animates the fitted
    bounds back over 400 ms. `crates/ui/src/shell.rs` now has the camera half. `UiState` keeps
    `phone_map_centre`/`phone_map_zoom` (`None` = the fitted view) and clears them whenever the page opens,
    closes or a photograph takes over, so every fresh page still fits its places. `phone_map_camera` moves the
    centre by the drag at the current `zoom.exp2()` scale through `sortlens_geo::project`/`unproject`, wraps
    longitude at the antimeridian and stops latitude at the Mercator limits; a pinch adds
    `log2(zoom_delta)` and clamps to `[PHONE_MAP_MIN_ZOOM, places::MAX_ZOOM]`. `phone_places_map` now senses
    `click_and_drag`, applies a pinch that starts on the canvas before the frame is painted (and skips panning
    while two fingers are down), and paints a 40-point locate control named `Show all places` that clears the
    camera. All six catalogues carry that row. The canvas's spoken label now names the zoom and the gestures:
    `Map of 3 photo(s) with a location, in 2 pin(s) at zoom 1.0; drag to pan, pinch to zoom, and tap a pin to
    see its photos.` Tests: `the_phones_places_map_pans_zooms_and_locates` first failed on the label that named
    no zoom; it now opens the page, parses 1.0, drags 24 points left and reads the Brighton pin 24 points left
    at the same latitude, pinches 100→120 points apart and reads a deeper zoom, then taps `Show all places` and
    reads the fitted zoom and pin back. `the_map_camera_wraps_the_antimeridian_and_stops_at_the_poles` pins the
    edge arithmetic: a drag from 179.9E comes out west, a drag south stops at the Mercator limit, and a pinch
    clamps at both ends of the zoom range. The existing pin test still passes unchanged. Gates: all 363
    `sortlens-ui` tests, `cargo fmt --all -- --check`, workspace clippy `-D warnings`, full `cargo xtask ci`,
    `cargo xtask snapshot`, and `cargo xtask mobile ios` are clean; `cargo xtask mobile android` still cannot
    run (`ANDROID_NDK_HOME` unset, no `aarch64-linux-android-clang`), `cargo xtask deny` reports `cargo-deny`
    not installed, and no screenshot/simulator gesture pass was taken. Still M7's: the Map/Satellite/Hybrid
    style menu — it needs imagery to switch to, so it lands with the consent-gated online tiles and their own
    credit — and the handoff's screen-space clustering, which the next entry lands, then the real-device
    pass.
  - **Progress (2026-11-30, M7's screen-space clustering): the map's pins group into the handoff's
    75-point cells, and a merged pin opens its cluster sheet.**
    The audit above is the reference: `ios-app/src/utils/mapClustering.ts` buckets markers into 75-point cells
    of the visible canvas (`CLUSTER_PX`), drops points more than two cells outside it, averages each cell into
    its pin, sorts densest first and keeps `MAX_MARKERS` (80), clamping the cell to sixteen points; `places.tsx`
    opens the viewer straight from a one-image marker and its `ClusterSheet` — the count over the coordinate the
    cluster's images average to, then those images in three columns — from any other, and debounces the regroup
    by 180 ms after `onRegionChangeComplete`. `crates/ui/src/places.rs` now holds the arithmetic: `CLUSTER_PX`,
    `MAX_MARKERS`, `ScreenCluster` and `screen_clusters(points, size, cell, most)`, the handoff's bucket sort
    over canvas pixels with its sixteen-point cell floor, its two-cell off-canvas guard and its densest-first
    cap, tie-broken by the earliest member so the same points always give the same pins in the same order.
    `phone_places_map` projects the page's rows through the camera it already has and clusters them every
    frame — which is what makes the grouping follow a pinch or a drag — paints the summed count on a pin sized
    by `places::pin_radius`, and names it `Map pin: {title}, {count}` for one place or
    `Map pin: {photos} in {places} places` for several. A one-place pin still opens that place's row; a merged
    pin sets the new `UiState::phone_map_cluster` (`PhoneMapCluster { centre, photos }`), and the page paints
    the handoff's sheet under the map: the count, `places::coordinate_label` of the mean coordinate, the
    photographs in the same three-column grid, and a `Done` row. Back closes the sheet before the place and
    before the page, a one-place pin or a row tap clears it, and every place the page already forgot its camera
    (opening, closing, growing past the phone, a photograph opening the viewer) now forgets the sheet too. The
    merged pin's photograph list is kept rather than re-derived: the grouping follows the camera, and a sheet
    that changed under a pan would not be the sheet the person opened.
    Tests: `pins_in_one_screen_cell_are_one_pin_at_their_average`, `a_frame_draws_the_densest_eighty_pins_and_no_more`
    (cap, densest first, stable order) and `a_point_far_outside_the_canvas_makes_no_pin` (the off-canvas guard and
    the sixteen-point floor) pin the arithmetic. `the_phones_places_map_groups_pins_as_its_camera_moves` first
    failed on the page's single pin per place: it now opens the page on a fitted view of two towns and reads
    `in 2 pin(s)`, sets the camera to zoom 6 and reads `in 1 pin(s)` with `Map pin: 3 photos in 2 places`, taps
    that pin and reads the sheet's `3 photos`, all three file names and the `50.82N 0.31E` average, closes it
    with back, then taps `Show all places` and reads the two pins again.
    Gates: all 367 `sortlens-ui` tests, `cargo fmt --all -- --check`, workspace `cargo clippy --workspace --all-targets
    -- -D warnings`, the full `cargo xtask ci` (workspace tests plus layers, roots, assets, version, attribution, a11y,
    docs, templates and workflows), `cargo xtask snapshot` (five CLI golden outputs) and `cargo xtask mobile ios` are
    clean; `cargo xtask mobile android` still cannot run (`ANDROID_NDK_HOME` unset, no `aarch64-linux-android-clang`),
    `cargo xtask deny` still cannot run (`cargo-deny` is not installed), and no screenshot or simulator gesture pass was
    taken — the new test drives the real shell tree, which is interaction evidence, not a screen recording.
   - **Progress (2026-11-30, M7's style menu and consent-gated tiles): the phone's map has the handoff's
     style stack, and an online style asks before it fetches a tile.**
     The audit above (`places.tsx`) puts a style menu over its locate control. The desktop Places view already had the
     choice — `places_online_style`, `places_online_consent`, `places_online_prompt`, `places::OnlineMap` and
     `places::OPENFREEMAP_CREDIT` — so this slice is the phone's way in, not a second map.
     `crates/ui/src/shell.rs` now grows the handoff's top-right stack: a 40-point `Layers` control named `Map style`
     above the locate control opens `phone_map_style_sheet` under the canvas, listing `OpenFreeMapStyle::ALL` under
     `OpenFreeMap · online` and `places::MapStyle::ALL` under `Offline map`, through the desktop's own
     `style_menu_row`. Picking an online style without consent sets `places_online_prompt` and swaps the rows for the
     desktop dialog's sentences — the style, what goes to tiles.openfreemap.org, that the photographs, their names and
     locations and this library do not, the offline fallback, and `OPENFREEMAP_CREDIT` — every line announced, with
     `Not now` and `Use online map`. Consent and the chosen style are the session's answer; `Not now` clears the
     question and changes nothing. `phone_basemap(consent, style, renderer, failed)` is the one gate: only all four
     draw OpenFreeMap, and `PhoneBasemap::Land` otherwise, so a frame with no wgpu renderer keeps the credited land
     instead of claiming a basemap it never fetched. When it is online, `phone_places_map` creates, aims and
     `set_style`s the `OnlineMap` at its own camera every frame, draws it under the pins, and prints and announces
     the map's own `attribution()` (falling back to `OPENFREEMAP_CREDIT`); otherwise the Natural Earth credit is what
     is printed, so the credit always names the frame that was drawn. `apps/sortlens-mobile/src/lib.rs` now hands the
     host's renderer in the way the desktop app does (`places_render.set(frame.wgpu_render_state())`), which is what
     lets a phone draw the online map at all; no renderer keeps the offline map rather than panicking. Back closes the
     style sheet (and an unanswered question) before the cluster sheet, the open place or the page, and closing the
     page drops the sheet and the live map.
     Tests: `the_phones_places_map_asks_before_it_fetches_online_tiles` first failed with `Map style is in the tree`
     against a tree holding only the credit, Locate, the pin and the canvas; it now opens the page on the credited
     land with no OpenFreeMap credit, reads every online and offline style in the sheet, picks `Dark`, reads the
     question and `OPENFREEMAP_CREDIT`, declines with `Not now` and finds no consent, no style, no map and the land's
     credit still printed, then accepts and finds the session answer recorded with no map built (no renderer) and the
     land's credit still the announced one, and finally picks `Ink` and finds the online choice dropped and the sheet
     closed. `the_phones_online_basemap_needs_consent_a_style_a_renderer_and_health` pins the gate's four conditions.
     Gates: all 369 `sortlens-ui` tests, all 75 `sortlens-mobile` tests, `cargo fmt --all -- --check`, `cargo
     clippy -p sortlens-ui --all-targets -- -D warnings`, `cargo check -p sortlens-mobile` and the full `cargo
     xtask ci` (workspace tests plus layers, roots, assets, fonts, version, attribution, a11y, docs, templates
     and workflows) and `cargo xtask mobile ios` are clean; `cargo xtask snapshot`, `cargo xtask mobile
     android` (still no NDK) and `cargo xtask deny` were not run this tick, and no simulator or device
     gesture was taken — these tests drive the real shell tree, not a screen recording.
     Still M7's: the on-device pass over the canvas, the sheet and the online map (the paired iPhone is still
     `unavailable` and the booted iPhone 17 is a simulator); a drawn online tile has no automated evidence here
     because the test frames have no wgpu renderer, so the desktop's GPU screenshot scene remains the only pixel
     proof of OpenFreeMap's map in this tree; and a map that fails to draw falls back to the land with its credit but
     no sentence saying why — that failure line and Retry are the next polish, and the entry below lands them.
  - **Progress (2026-11-30, M7's failed online map): the map says why it fell back, and Retry rebuilds it.**
    The audit above (`places.tsx`) puts the online map behind a glass stack with no dead end; the desktop
    Places footer already paints `OpenFreeMap could not draw: {error} · showing the offline map` with a
    Retry action, but the phone's canvas silently kept the credited land when an OpenFreeMap frame failed.
    `crates/ui/src/shell.rs` now reads the held map's `failure()` before choosing the basemap and, when it
    is set, paints the same sentence under the credit in the reject colour plus a 44-point `Retry` control.
    `Retry` calls `places::OnlineMap::retry`, which drops the failed map and rebuilds it at its last camera
    with the chosen style; the next healthy frame draws OpenFreeMap again, and until then the credit stays
    the shipped land's because that is the frame that was drawn. The line sits inside the map body, so it is
    reachable while the style sheet or a cluster sheet is open and disappears with the page.
    `crates/ui/src/places.rs` gains a `#[cfg(test)] fail_for_test` because a real failure comes from
    `show`, which needs a wgpu frame the test harness does not have; it injects only the record the frame
    already reads and adds no second error path.
    Test: `the_phones_places_map_says_why_online_failed_and_retries` first failed with the page's spoken tree
    naming only Brighton, the Natural Earth credit, Locate, the style control, the pin and the canvas; it now
    opens on a chosen online style with an injected `connection failed`, reads the failure sentence and
    `Retry`, confirms the land's credit and no OpenFreeMap credit, taps `Retry`, and requires the held map's
    failure to be gone and the sentence to leave the frame. Gates this tick: all 370 `sortlens-ui` tests,
    `cargo fmt --all -- --check`, `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, the full
    `cargo xtask ci` (workspace tests plus layers, roots, assets, fonts, version, attribution, a11y, docs,
    templates and workflows), `cargo xtask snapshot` (five unchanged goldens), `cargo xtask mobile ios` and
    `cargo xtask deny` (advisories, bans, licenses and sources) are all exit 0. `cargo xtask mobile android`
    still cannot run: this Mac's NDK has no `aarch64-linux-android-clang`, so the Android cross-check is an
    environment gap, not a passing gate. No simulator or device gesture was taken, so this is interaction
    evidence from the real shell tree, not a screen recording.
    Still M7's: the on-device pass over the canvas, the sheet, the online map and this fallback (the paired
    iPhone is still `unavailable` and the booted iPhone 17 is a simulator), and a drawn online tile still has
    no automated evidence here because the test frames have no wgpu renderer.
- [ ] **M8 — Secure server connection and remote viewing.** Threat-model pairing, authentication, authorization, transport, discovery, credential storage, replay/revocation, server identity and deployment before enabling remote use. Replace or wrap plaintext transport with authenticated encryption; validate certificate/peer identity, rate-limit pairing with cryptographic randomness, use per-device scoped revocable tokens and secure storage. Provide explicit user-controlled source selection and connectivity state. Implement paged remote library, thumbnails and an appropriately bounded detail/preview protocol; support timeouts, cancel, cache limits, offline/stale state and server restart. Verify real server integration, unauthorized and revoked requests, MITM/certificate failure, VPN or TLS route from a second network, and that neither secrets nor originals leak to logs. Do not treat the existing upload-only phone UI as remote browsing.
  - **Amended 2026-12-04 (SL-J11):** "explicit user-controlled source selection" is SL-J11's phase 3, and the paired-desktop screen SL-J11 replaces is not remote browsing. That phase adds first-run "where are your photos", Settings → Library source and a source chip carrying this M8 connectivity state; it does not relax the transport, identity or revocation requirements above, which are the Server source's floor.
  - **Progress (2026-12-01, M8): the phone's paired bearer token moves out of `config.toml` into the platform secure store.**
    The reference keeps its session token in `expo-secure-store` (M0 above), which is the iOS Keychain;
    this phone build kept its paired token in the settings document, where any reader of the app's
    container could take it. `apps/sortlens-mobile/src/secret.rs` adds a `Vault` (get/set/delete) with
    two implementations: the iOS Keychain through `sortlens_mobile_secret_get/set/delete` in
    `apps/sortlens-mobile/ios/main.m` (a generic-password row, service `app.sortlens.mobile`,
    `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, so a background upload can read it and an iCloud
    backup cannot carry it to another phone), and a JSON map in a 0600 file beside the catalogue for a
    host whose bridge has not landed. `App::new` opens the vault, adopts a token the previous build left
    in the settings file — it is written to the vault first, then cleared and flushed, so a Keychain
    refusal cannot lose the pairing — and hands the link that token; `save_link` writes the address and
    device to `config.toml` and the token only to the vault; `SendForget` deletes it there too. The
    settings field stays for the migration read and is documented as legacy. Tests, all in `secret`:
    `a_paired_token_moves_out_of_the_settings_file` (red first — the file still printed the token — green
    after the move and its flush), `an_unpaired_phone_adopts_nothing`,
    `the_vault_survives_a_restart_and_forgetting_removes_the_token`, and
    `the_fallback_file_is_private` (mode 0600). Gates: `cargo xtask ci` — fmt, clippy, the workspace
    and doc tests (the phone crate's 79 included), layers, roots, assets, fonts, version, attribution,
    a11y, docs, templates and workflows — exit 0; `cargo xtask mobile ios` builds the
    `aarch64-apple-ios` static library and host with the new bridge, exit 0, and `main.m` also passes
    `xcrun clang -fsyntax-only` against Xcode's iPhoneSimulator 27.2 SDK. No simulator or device run was
    taken this tick, so the Keychain branch is compiled and syntax-checked, not exercised on a phone;
    the host tests exercise the fallback file. `cargo xtask mobile android` was not run (the NDK gap
    recorded under M7 stands), and this slice changes no Android-only code. **Next is M8's transport and server identity** —
    authenticated encryption and a pinned server certificate, which the login and People screens wait
    on; Android's Keystore bridge is owed so its token leaves the fallback file.
  - **Progress (2026-12-01, M8): the pairing code and device token draw from the OS CSPRNG, and a wrong code is compared without an early exit.**
    The server minted both from wall-clock seconds, process id and nanoseconds, which an onlooker can
    predict; a six-digit code also compared with `!=`, which stops at the first differing byte.
    `crates/remote/src/pairing.rs` adds `os_entropy()` — 32 bytes from `getrandom`'s operating-system
    source, with no fallback — and `codes_match()`, a full-length XOR compare. `generate_code` and
    `generate_token` now take those 32 bytes; the token is still the crate's own SHA-256 as 64 lowercase
    hex. `apps/sortlens-server/src/main.rs` draws the first code and each ten-minute rotation from
    `os_entropy()` and exits with the source's error rather than rotate to a guessable code, and the
    old `entropy()` mix is gone. `apps/sortlens-server/src/api.rs` draws the token material before the
    gate redeems, so a host whose random source fails answers 500 without spending the code.
    Test: `the_pairing_material_is_drawn_from_the_operating_system` was red first (the function did not
    exist; the old test took caller-chosen strings), then proves two 32-byte draws differ, the code is six
    digits and the token 64 lowercase hex; `a_wrong_code_is_compared_without_an_early_exit` proves the
    equal, same-length-wrong, short and long cases. The pre-existing five-attempt lockout is unchanged.
    Gates: `cargo test -p sortlens-remote -p sortlens-server` (37 remote and 14 server tests, the two
    red-then-green tests included), `cargo fmt --all -- --check`, `cargo clippy -p sortlens-remote
    -p sortlens-server --all-targets -- -D warnings`, the full `cargo xtask ci`, `cargo xtask deny`,
    `cargo xtask snapshot` (five unchanged goldens) and `cargo xtask mobile ios` all exit 0. `cargo
    xtask mobile android` still cannot run: the NDK here has no unversioned
    `aarch64-linux-android-clang`, the same environment gap recorded under M7, so the Android
    cross-check did not pass. No simulator or device run was taken. **Next is M8's transport and server
    identity** — authenticated encryption and a pinned server certificate; this slice makes the
    pairing material unpredictable but does not encrypt the wire.
  - **Progress (2026-12-01, M8): the server can serve TLS 1.3 with an identity it mints once, and a client trusts only the certificate whose SHA-256 it pinned.**
    Until this slice the wire was plain HTTP: a host on the same network could read the pairing code,
    the bearer token and every photograph. `crates/remote/src/tls.rs` adds `Pin` — the SHA-256 of the
    server certificate's DER, printed `sha256:<hex>` and parsed from either form — `Identity`, the
    server's certificate and PKCS#8 key behind rustls's ring provider with TLS 1.3 as the only
    version, and `TlsTransport`, a `Transport` whose custom `ServerCertVerifier` compares the leaf
    against the pin and refuses a different one before a request byte is written; the refusal is
    `ClientError::Identity { pinned, seen, reason }`, so the message names both digests. `client.rs`
    moves the request framing into one `exchange` over `Read + Write`, shared by `TcpTransport` and
    `TlsTransport`, so the plaintext and encrypted paths cannot drift. `apps/sortlens-server/src/identity.rs`
    mints an ECDSA P-256 self-signed certificate on the first `--tls` start, stores
    `server-identity/{cert.der,key.der}` beside the catalogue, writes the key 0600 (and repairs a
    widened mode), and refuses a half identity instead of silently reminting one a phone may already
    pin; `main.rs` prints `listening https://…`, `tls fingerprint sha256:…` and the identity's
    directory, completes the handshake before the HTTP parser sees a byte, and sends `close_notify`
    so the shared read reaches a clean end. `http.rs` now reads and writes any `Read`/`Write`. Plain
    HTTP stays the default, so the desktop supervisor, the loopback tests and the phone's existing
    link are unchanged. Tests: `apps/sortlens-server/tests/tls.rs` was red first (the module did not
    exist) and now drives the real binary over TLS — health, pair and the snapshot behind the
    handshake (`a_pinned_client_pairs_and_holds_the_library_over_tls`); two servers minting different
    pins with the impostor refused and both digests named (`a_different_server_identity_is_refused`);
    the same fingerprint and a 0600 key across a restart (`the_server_identity_survives_a_restart`);
    a plaintext client getting no HTTP answer (`a_plaintext_client_gets_no_http_answer_from_a_tls_server`);
    and the identity's own directory holding exactly the certificate and key
    (`the_identity_is_its_own_directory`). Unit tests cover the published SHA-256 of the empty input,
    the printed form's round trip and malformed pins, an unusable identity failing at load,
    mint-once/private mode, and the half identity's error naming the way out. Gates: `cargo test -p sortlens-remote -p sortlens-server` (40 remote and 21 server tests, the red-first TLS suite included), `cargo fmt --all -- --check`, `cargo clippy -p sortlens-remote -p sortlens-server --all-targets -- -D warnings`, the full `cargo xtask ci`, `cargo xtask deny` (advisories, bans, licenses and sources), `cargo xtask snapshot` (five unchanged goldens), `cargo xtask mobile ios` (the `aarch64-apple-ios` static library and host with rustls/ring) and `cargo xtask mobile android` (with `ANDROID_NDK_HOME` naming the installed NDK 26.3, so the xtask hands `cc` its `aarch64-linux-android26-clang`) all exit 0. No simulator or device gesture was taken: the paired iPhone 15 is reported `available (paired)`, but this build has no phone-side pin, so an on-device pass would not exercise this slice.
    **Next is the phone's half of M8** — carry the printed fingerprint into pairing, keep it in the
    Keychain vault beside the token, and make `DesktopLink` use `TlsTransport`, then take the
    on-device pass. Until that lands, TLS is a server and shared-client capability, not a phone
    connection, and the login and People screens still wait.
  - **Progress (2026-12-01, M8's phone link): a held fingerprint makes the phone's wire TLS-only, and the pin lives in the vault beside the token.**
    The previous entry's next step, minus the one piece a person still needs on a screen: this tick lands
    the storage and transport half. `crates/remote/src/client.rs` gains `Wire` — `Plain` without a pin,
    `Pinned` with one — chosen before the first request byte, so a phone holding a fingerprint has no
    plaintext path at all, and `SendQueue::spawn_on` carries the pin through every upload a run makes.
    `apps/sortlens-mobile/src/send.rs`'s `DesktopLink` keeps the pin and uses it for pairing, the
    connection test and the send run; `secret.rs` keeps it under `sortlens_tls_fingerprint` in the
    platform vault, `adopt_pin` moves a hand-written `tls = "sha256:…"` out of `config.toml` into the
    vault on the first frame, and Forget clears it with the token. Tests:
    `a_pin_puts_tls_on_the_wire_before_any_request_byte` reads a TLS handshake record where the plain
    `GET` would be and the plain `GET` without a pin; `a_pinned_fingerprint_moves_out_of_the_settings_file`
    was red first (`adopt_pin` did not exist and the file kept the text) and now proves the text leaves
    `config.toml`; `forgetting_a_pairing_clears_the_fingerprint` and
    `forgetting_the_desktop_drops_the_pinned_fingerprint` pin the two clear paths.
    **Still open:** the pairing form has no fingerprint field, so today a pin is set by writing `tls =
    "sha256:…"` into the settings document before launch (the adopt path a field will reuse); no device
    or simulator run over a TLS desktop was taken, because the test frames have no TLS desktop.
    Next: the pairing form's fingerprint field, then the on-device pass, then Android's Keystore bridge.
  - **Progress (2026-12-01, M8's pairing form): the phone's form carries the desktop's printed fingerprint, so a pinned wire is typed on a screen, not written into a file.**
    The previous entry's next step: `crates/ui/src/shell.rs`'s send section asked for an address, a port and a
    code, and a pin could only be set by writing `tls = "sha256:…"` into `config.toml` before launch. The form
    now asks for the fingerprint between the port and `Test connection`, with rows in all six catalogues;
    `fingerprint_ready` treats empty as the plain link and keeps `Test connection` and `Pair` disabled, in the
    reject colour, with the sentence that says what a fingerprint is, while the typed digits are not 64
    hexadecimal digits after an optional `sha256:` — so a typo costs no attempt. `Action::SendPair` and
    `Action::SendTest` carry the text trimmed; `apps/sortlens-mobile/src/send.rs` adds `typed_pin` (empty means
    none, otherwise `Pin::parse` is the wire's authority) and `DesktopLink::pair`/`test` take the pin, so a
    pairing's first byte is the TLS handshake and a failed attempt adopts no digest — `poll_pair` keeps the
    typed pin only beside the token it carried, and the existing `save_link`/`remember_pin` path writes it to
    the vault with that token, so the next launch reopens pinned. The connection test takes the same pin, so a
    `--tls` desktop is no longer reported unreachable by a plaintext probe.
    Tests: `the_typed_fingerprint_is_the_wire_pin_or_the_reason_it_is_not` (empty, whitespace, the printed
    line, bare uppercase hex, a short digest and non-hex digits); `a_typed_fingerprint_puts_tls_on_the_wires_first_byte`,
    a listener that reads one byte and closes: with the pin it is a TLS handshake record, without one it is the
    plain `POST` — the wire choice proved without minting a certificate, which `sortlens_remote` already does for
    the verifier; `a_paired_fingerprint_lands_beside_the_token`, which gives `poll_pair` a successful answer
    carrying a pin and proves the digest, token and device land together; and `a_failed_pairing_stores_nothing`,
    which now also proves a refusal adopts no pin.
    The shell's `the_send_section_pairs_sends_and_forgets` gained the field, the trimmed hand-over and the
    malformed case; it cannot pass against the pre-slice form, which has no `Fingerprint` label or
    `send_fingerprint` field (`git show HEAD:crates/ui/src/shell.rs` has neither).
    Gates this tick: `cargo fmt --all -- --check`; `cargo clippy -p sortlens-ui -p sortlens-mobile
    --all-targets -- -D warnings`; the phone's six fingerprint/secret tests and the shell's
    `the_send_section_pairs_sends_and_forgets`; `cargo xtask snapshot` (5 golden tests, after removing two
    AppleDouble `._` files this volume had left in the golden folder); `cargo xtask deny` with its advisory
    cache on APFS, because the repo-local advisory database on this volume gains `._RUSTSEC-…` companions
    that cargo-deny refuses to parse; `cargo xtask mobile ios`. `cargo xtask mobile android` could not run:
    `ANDROID_NDK_HOME` is unset and no NDK sits at the Homebrew path, unchanged from the last tick.
    Full `cargo xtask ci`: passed — workspace clippy and tests, then layers, roots, assets, fonts, version,
    attribution, a11y, docs, templates and workflows.
    **Still open:** the on-device pass over a `--tls` desktop (the paired iPhone is reported `unavailable` and
    the booted iPhone 17 is a simulator, so no phone gesture was taken), and Android's Keystore bridge.
    Next: the on-device pairing pass, then the Keystore bridge, and then M8's remaining threat-model items
    (revocation tests, discovery, deployment limits) before any claim of secure access from an untrusted
    network; plain HTTP stays the default and LAN binding stays unsafe Internet access.
  - **Progress (2026-12-01, M8's re-pairing revocation): pairing again from the same installation replaces its old token instead of leaving an orphan.**
    The previous entries' "revocation after re-pairing" item, taken as the unblocked M8 slice: both physical
    iPhones report `unavailable`, so the on-device pass still needs a person at a phone, and Android's
    Keystore bridge is a separate platform slice; this item was independent of both. `crates/remote/src/pairing.rs`
    mints `generate_install_id` — 128 bits of OS entropy as 32 lowercase hex, documented as an installation
    label rather than a credential. `DeviceToken` gains an optional `install` (`default` on load and omitted
    when empty on save, so a schema-1 token file from the previous build still opens).
    `TokenStore::issue_for_install` drops every row for that installation except the exact token being
    re-issued and saves once, so the revocation is on disk before the pairing answer; `issue` keeps its old
    signature for callers that have no installation. `apps/sortlens-server/src/api.rs`'s `/pair` reads and
    validates `install` (400 for anything but 32–64 lowercase hex), passes it to the store, and still accepts
    an older caller that sends no field. `crates/remote/src/client.rs` adds `pair_request_with_install` and
    `Client::pair_with_install`, omitting the field when empty. The phone keeps the id as a top-level,
    non-secret `PhonePrefs::install`; `prefs::ensure_install` mints it once and flushes the document,
    `DesktopLink::with_install` carries it, and every pairing now sends it.
    Tests: red first — the server test failed against the old `/pair` because the first token still answered
    after the second pairing. `a_re_paired_installation_loses_its_old_token` pairs the same installation twice
    against a real server and proves the old token is 401 `unknown token` on both `/api` and `/thumb`, the
    new token reads, a second installation keeps its row, a malformed id is 400, and `remote-tokens.json`
    holds one row per installation with no old token. `re_pairing_an_installation_revokes_its_previous_token_and_keeps_others`,
    `a_token_file_from_before_installations_still_loads`, `a_malformed_installation_id_is_refused`,
    `an_installation_pairing_request_carries_its_id_only_when_there_is_one`,
    `pairing_with_an_installation_sends_it_and_keeps_the_token`, `the_pairing_material_is_drawn_from_the_operating_system`
    (the id's 32-hex shape), `the_installation_id_is_minted_once_and_survives_a_relaunch`, and
    `a_pairing_request_carries_the_installation_id` (the phone's actual wire body through a capturing fake
    server) cover the rest. Gates: the red-then-green `cargo test -p sortlens-remote -p sortlens-mobile
    -p sortlens-server` (87 phone, 46 remote, 5 server unit, 6 client, 6 loopback and 5 TLS tests),
    `cargo fmt --all -- --check`, `cargo clippy -p sortlens-mobile --all-targets -- -D warnings`, the full
    `cargo xtask ci` (workspace clippy with `-D warnings`, workspace tests, and the layering, roots, assets,
    fonts, version, attribution, a11y, docs, templates and workflows checks) and `cargo xtask mobile`
    (Android and iOS checks) all exit 0.
    **Still open:** the on-device pass over a `--tls` desktop, Android's Keystore bridge, server discovery,
    deployment limits, and the login and People screens, which follow those items. Next: Android's Keystore
    bridge, then server discovery and deployment limits, unless a person and an unlocked paired phone become
    available for the on-device pass first.

  - **Progress (2026-12-01, M8's deployment limits): a LAN bind now serves the pinned identity, and every start says what it exposes.**
    The plan's next item after revocation, and the unblocked half of M8's remaining security work. The two
    physical iPhones still report `unavailable` on `xcrun devicectl list devices`, so the on-device pass
    still needs a person at a phone; Android's Keystore bridge has no host to land in yet —
    `apps/sortlens-mobile` carries only `[package.metadata.android]` for cargo-apk and the native activity,
    no Java or Kotlin layer, and `cargo-apk` is not installed on this machine — so that needs a host
    decision before it can be written. `sortlens-server --bind lan` used to serve every interface in
    plaintext with nothing said: the six-digit code, each bearer token and every upload crossed the network
    unencrypted, and only the flag's name hinted at it. `apps/sortlens-server/src/main.rs` now decides a
    `Deployment { lan, tls }` from the flags before a catalogue or a socket is opened: a LAN bind serves the
    pinned TLS identity the process already prints unless `--allow-plaintext-lan` asks for plain HTTP by
    name, loopback is unchanged (the default, `http://127.0.0.1:…`), and an explicit `--tls` still pins a
    loopback one (a first LAN start mints that identity beside the library, exactly as `--tls` already
    did). Every start prints one `deployment …` line naming its limit — loopback only, a pinned-TLS
    LAN link the phone reaches by typing the printed address and fingerprint, or a plaintext LAN link whose
    codes and tokens cross unencrypted and whose port must never be forwarded — and `--help` gained
    `--allow-plaintext-lan` and the same limit. `crates/remote/src/supervise.rs` now parses the
    `listening https://…` line a LAN start prints, so the desktop's supervisor still learns the port.
    Tests, red first against HEAD's server (`a_lan_bind_without_the_opt_in_serves_pinned_tls_and_says_so`
    failed because a LAN start was plaintext, `the_explicit_plaintext_lan_opt_in_starts_and_says_what_it_exposes`
    because the opt-in did not exist): `apps/sortlens-server/tests/deployment.rs` runs the real binary and
    proves the implied-TLS start, its 64-hex printed fingerprint, the explicit plaintext opt-in, that
    no identity is printed there, and both `deployment` lines;
    `a_lan_bind_serves_pinned_tls_unless_plaintext_is_asked_for_by_name`,
    `the_deployment_line_states_what_a_start_exposes` and
    `the_usage_names_the_plaintext_opt_in_and_the_deployment_limit` pin the decision and its words without a
    socket, and `the_startup_lines_parse_and_nothing_else_does` covers the https line.
    Gates: `cargo test -p sortlens-server -p sortlens-remote` (46 remote unit, 8 server unit, 6 client, 6
    loopback, 5 TLS and 2 deployment tests) exit 0; `cargo fmt --all`, clippy on the three touched crates,
    the full `cargo xtask ci` (workspace clippy with `-D warnings`, workspace tests plus the layering,
    roots, assets, fonts, version, attribution, a11y, docs, templates and workflows checks), `cargo xtask
    snapshot`, `cargo xtask docs`, `cargo xtask mobile ios` and `cargo xtask mobile android` (NDK 26.3) all
    exit 0. `cargo xtask screenshots` was also run: it differs in 24 of 31 scenes on this machine, with and
    without the craft fonts embedded, and no UI source, font or baseline is in this diff, so that run
    reports the rasteriser rather than the slice.
    **Still open:** DNS/NAT/reconnect behaviour, the on-device discovery pass (iOS asks for local-network
    access the first time the form listens), the on-device pass over a `--tls` desktop, Android's Keystore
    bridge (needs an Android host project) and the login and People screens. The LAN change is deliberate for
    anyone who served a trusted LAN in plaintext: `--allow-plaintext-lan` restores that wire in one word, and
    the printed line says what it costs. Next: the on-device discovery pass if a person and an unlocked paired
    phone become available, otherwise reconnect behaviour for an interrupted send; the Android Keystore bridge
    still waits on an Android host project.
  - **Progress (2026-12-01, M8's reconnect): a send run that loses its desktop waits, resumes, and says which attempt it is on.**
    The previous entry's next step, and the remaining reconnect item inside M8. Until this slice anything but
    a landed upload ended a run: `send_one` returned `true` on the first `ClientError::Connection` and the
    worker stopped, so a phone that walked out of Wi-Fi range, or a Mac that slept between two photographs,
    failed that photograph *and every one after it* after each one's own connect timeout, and the person had
    to select the rest again. The resumable upload was already able to continue from the server's received
    count (`Content-Range`, `409 received`); nothing called it a second time. `crates/remote/src/send.rs` now
    carries a `Reconnect { attempts, delay_ms, cap_ms }` policy (default four more tries, 500 ms doubling to
    an 8 s cap, `wait()` bounded by the cap) and `SendQueue::spawn_reconnecting`; `spawn_on` is that with the
    default, so every existing caller keeps the new behaviour and nothing had to change at the call site. A
    refused connection re-enters `Client::upload` with the *same* `UploadItem`, hence the same transfer id, so
    the retry sends only the bytes the server did not receive; waits between tries are published on
    `SendReport::waiting` (`Attempt { next, total }`, counting the first try as 1) and cleared when the try
    starts. Two failures are deliberately not waited on: the run's opening `GET /health` (an address that
    never answered should say so at once, not hold a person at "Sending…"), and any `ClientError::Identity`
    refusal — a certificate that is not the pinned one is *not* a `Connection` error and still is not retried,
    so a phone is never talked into trusting a different identity by repeating the handshake. When the
    retries are spent the run still ends with one reason and records nothing as removable: only an ack puts an
    id into `to_remove`, so a re-read after a resume cannot drop a file the server never confirmed.
    `crates/ui/src/shell.rs` gained `SendSurface::waiting: Option<SendAttempt>` and the sentence
    "Waiting for the desktop — attempt {next} of {total}…" under the progress line, with Stop beside it (a
    wait is not a lock); a catalogue row in all six languages (the routed-key and the painted-literal audits
    read it). `apps/sortlens-mobile/src/send.rs` maps the report's `waiting` onto the surface. Tests, red
    first (with the retry removed, `a_desktop_that_stops_answering_is_waited_for_and_the_run_finishes` reported
    `sent: 1` and the same "could not reach the server" the old run ended on): `a_desktop_that_stops_answering_is_waited_for_and_the_run_finishes`
    (in-process TCP server drops one request, the run publishes attempt 2 of 4, all three land, and the
    server's staging holds exactly the files' bytes — a 600 KiB photograph, larger than one chunk, is not
    appended twice), `a_refusal_the_server_meant_is_not_retried` (a 422 is one failure, the run moves on and
    never waits), `a_desktop_that_never_comes_back_ends_the_run_with_one_reason` (one landing, one failure, one
    reason, exactly three attempts and nothing after them), `a_reconnect_policy_backs_off_and_stops_at_its_cap`
    (100/200/400/500/500/500 ms, totals, `attempts: 0` keeps the old stop), and the fake server now answers
    `409` for a chunk that does not start where its file ends, so a resume that appended twice would fail the
    byte count rather than pass quietly. In the shell, `the_send_section_pairs_sends_and_forgets` paints and
    then taps Stop while the wait is up, and the audit test `every_word_the_widgets_paint_is_a_catalogue_row` red
    on `{"ar: Waiting", …}` before the TSV landed; `an_unpaired_link_queues_nothing` asserts an unpaired link
    never says a run is waiting.
    Gates: `cargo test -p sortlens-remote -p sortlens-ui -p sortlens-mobile` (53 + 375 + 88, all green) and
    `cargo xtask ci` (fmt, clippy `--workspace --all-targets -D warnings`, `cargo test --workspace` — 58
    green suites, then layers, roots, assets, version, attribution, a11y, docs, templates, workflows), plus
    `cargo xtask snapshot` (5 goldens unchanged) and `cargo xtask mobile ios` / `mobile android` type-checks
    of the phone host against the new `send.rs` and shell (both finished with no warning), and `cargo xtask ios sim`,
    which built the host bundle and launched it on the `iPhone 17` simulator: its Library paints the six
    photos with the dock, the filter strip and the "Indexed 6 photos" toast, so the simulator build is healthy.
    Simulator only — both physical iPhones still report `unavailable`, so none of this replaces the
    on-device pass and nothing here claims one. Not re-run this tick: `cargo xtask screenshots`, because this
    machine's rasteriser already differs from the baselines in 24 of 31 scenes, and no committed scene paints a
    waiting run (the sentence needs `SendSurface::waiting`, which only a live queue sets).
    **Still open:** the on-device discovery pass and the on-device pass over an interrupted send (both need a
    person and an unlocked paired phone); DNS/NAT behaviour (a desktop reached from a second network by name
    rather than a typed address); background sending (iOS suspends the process, so a run resumed *after a
    suspension* is still a fresh queue); Android's Keystore bridge (needs an Android host project); and the
    remote client, login and People screens, which wait on those.
  - **Progress (2026-12-01, M8's discovery): a desktop announces itself, and the pairing form lists what it heard and fills itself from one tap.**
    The previous entry's next step, and the plan's last transport item before the client: an address was still
    typed. `crates/remote/src/discovery.rs` is the wire — one UDP datagram on port 51827, `SORTLENS/1`, the served
    port, the `sha256:…` digest (empty for a plaintext server) and a bounded name — with `Beacon::wire`/`parse`
    (a foreign packet, another version, a missing field, a bad port, an empty/too-long/control-bearing name and a
    non-digest fingerprint are each their own error), `Finder` (bind, read a window, collapse repeats, skip
    strangers) and `Announcer` (broadcast plus a loopback copy, stopped when dropped). The beacon is
    unauthenticated by design and carries no token, no library path and no file name: a forged beacon can only
    offer an address the pairing handshake then checks, and a pinned digest is still the wire's authority.
    `apps/sortlens-server/src/main.rs` gained `--announce` and `--name NAME`, prints `discovery udp 51827 as
    <name>` when it starts announcing, and names the flag in its usage and its pinned `deployment` line; the
    announcement is off unless asked for, because broadcasting a library's presence is the owner's choice.
    `apps/sortlens-mobile/src/send.rs` gained `DesktopLink::discover`/`poll_discover`/`found` on their own thread
    (the engine's way: the frame never blocks), `crates/ui/src/shell.rs` gained `SendSurface::discovering`,
    `discovered` and `discovery_ran` with `SendCandidate`, `Action::SendDiscover` and the form's `Find nearby
    desktops` button, `Use <name>` rows with their `address:port` and the no-answer sentence, rows in all six
    catalogues, and the desktop host answers the action with the sentence that names the phone app.
    Tests: `a_beacon_round_trips_and_names_what_a_phone_needs`, `a_stray_or_broken_datagram_is_not_a_desktop`,
    `a_listening_phone_hears_the_desktop_that_announced_itself` (a stranger's packet first, then the desktop,
    one collapsed row at the datagram's own source address); `an_announcing_start_is_heard_with_its_name_and_served_port`
    (`apps/sortlens-server/tests/deployment.rs`: the real process started with `--announce`, a `Finder` on the
    discovery port hearing it, the beacon's port equal to the port the `listening` line printed);
    `an_announced_desktop_becomes_a_row_that_fills_the_form` (the phone's link: discovering, the row's name, host,
    port and `sha256:…`, nothing paired and nothing stored); `the_send_section_finds_a_desktop_and_fills_the_form_from_it`
    (the shell: the button hands `Action::SendDiscover`, the looking sentence, the row fills address, port and
    digest, no `SendPair`, and the no-answer sentence).
   - **Progress (2026-12-02, M8's remote paging): the phone reads the paired desktop's library a page at a time.**
     The previous entry's next step, and M8's "paged remote library": every phone call so far was pairing,
     a health test or an upload, so a paired phone still could not read a single row of the library it was
     paired with. `crates/remote/src/client.rs` gained `RemotePhoto`/`RemotePage`, `page_from_result` (a
     result with no total, no offset, no photographs, or a photograph with no id is a typed refusal, because
     a phone that dropped a row would print a count its grid does not have), `page_answer`, `Client::page`,
     and `MAX_PAGE = 512`: the engine's `library.page` clamps no limit, so the client that carries a page over
     a network is the one that bounds it. The rows are the wire's own catalogue rows (id, name, width, height,
     size, rating, flag) and the call is the allow-listed `library.page` under the token's `read` scope, not a
     second API. `apps/sortlens-mobile/src/send.rs` gained `Shelf`, `DesktopLink::read_page`/`poll_page`/
     `page`/`page_error`/`reading_page`/`page_read`: the read runs on its own thread over the wire the pairing
     made (address, token, pinned certificate), one read at a time, and an answer whose offset is not the one
     asked for is refused rather than allowed to move under a finger. `forget` clears the page with the token,
     so a later pairing cannot paint the old desktop's rows. Tests: `a_page_of_the_desktop_library_reads_into_rows_a_phone_can_paint`,
     `a_page_with_an_unreadable_photograph_is_refused`, `a_paired_device_reads_the_library_a_page_at_a_time`
     (`apps/sortlens-server/tests/client.rs`: the real server, one row a page, the next offset walked, a window
     past the end empty with the true total), `the_phone_reads_a_page_of_the_desktops_library` (the link's
     worker against a stub desktop: `library.page` on the wire, 2 of 412 held) and
     `a_refused_page_is_a_sentence_not_an_empty_library`. No screen paints the page yet: the phone's browse
     surface and its thumbnails are the next rung, and they are the last thing between M8's wire and a remote
     library a person can see.
   - **Progress (2026-12-02, M8's remote browse screen): the paired desktop's library is a screen with its own rows and a bounded thumbnail window.**
     The previous entry's next step. `SendSurface` (the one struct the host hands the shell every frame) gained
     `remote: Option<RemoteBrowse>`; its `RemoteRow`s are the wire's catalogue rows and its `offset`/`total`/
     `reading`/`may_read_more`/`error` are the page's state, so the screen has no second source of truth. `More`
     in the phone bar now offers `Desktop library` when the phone is paired; it opens `UiState::phone_shelf`, a
     full-bleed screen that stands the local bar and grid down while it is up. Its header is the back control
     (`This phone's library`, a 44-point row), then `Desktop library`, `Paired with <host>:<port>` and
     `{position} of {total}`; a read in flight says `Reading the desktop's library…`, a first unanswered read
     says `Loading desktop photos…`, a refusal says `The desktop's library could not be read: <reason>` and
     never empties the rows already held, and an empty page says so. The rows are a two-column grid of 1:1 cells:
     the host's texture when it has arrived, otherwise the filename's initial, with the filename over a dark
     strip; each cell is a named, clickable `RemoteRow` whose tap is `Action::OpenRemotePhoto(id)` (the next
     slice's viewer). `Load more photos` appears only when the host knows another page exists and asks for
     `Action::SendBrowseMore`. The system back closes only this screen — keeping the rows for the next visit and
     restoring the local shell in the same frame — because the page on top of it already owns its own back.
     `apps/sortlens-mobile/src/send.rs` feeds it: `DesktopLink::remote()` builds the surface from the held page,
     `want_thumbnail` dedupes against held, wanted, failed and in-flight rows, and one `sortlens-thumb` worker at
     a time reads `GET /thumb/<id>/<edge>` over the same paired wire at `REMOTE_THUMB_EDGE = 320`. The byte cache
     is 64 rows in FIFO order, the request queue is capped at 128, a failure is forgotten for that row only, and
     `forget` clears the shelf with the token so a later pairing cannot paint the old desktop. The host decodes
     each answer with `sortlens_thumbs::decode_image` and uploads it as `remote-<id>`; the shell keeps a
     `REMOTE_THUMB_LIMIT = 64` FIFO window of textures, so neither the bytes nor the GPU copies grow with a long
     browse. Public pieces: `RemoteBrowse`, `RemoteRow`, `REMOTE_THUMB_LIMIT`, `Action::SendBrowse`,
     `SendBrowseMore`, `SendThumbnail(u64)`, `OpenRemotePhoto(u64)`, `REMOTE_PAGE_LIMIT = 24`. Six catalogue rows
     and the mobile notice row were added to every translated catalogue. Tests:
     `the_paired_desktops_library_is_a_screen_with_its_own_rows` (the screen's header and count, no local bar or
     `All Photos`, the reading and refusal sentences, a cell asking to open row 7, and the system back restoring
     the shell while keeping the page), `pairing_offers_the_desktops_library_without_taking_over_the_phones_own`
     (unpaired has no offer; paired has it beside its own `Library`),
     `the_desktops_screen_asks_for_its_cells_and_holds_no_more_than_its_limit` (only this page's rows are asked
     for; the 65th texture releases the first) and `the_phones_desktop_thumbnails_are_bounded` (a stub desktop,
     each answer carries the id asked for, the oldest bytes fall out at 64, and a held row starts no worker).
     `cargo test -p sortlens-ui` (378) and `cargo test -p sortlens-mobile` (91) pass; `cargo xtask ci`
     (fmt, clippy, every test, layers, roots, assets, fonts) and `cargo xtask docs` pass, and `cargo xtask
     mobile` passes with `ANDROID_NDK_HOME` naming NDK 26.3. `cargo xtask screenshots` is not usable on this
     machine: 24 of 30 scenes differ only in the `⌘K` shortcut glyph because craft-fonts are not embedded
     (`CRAFT_FONTS_DIR` unset), so no baseline was rewritten and this slice claims no visual pass. Not done here: a remote
     photograph still opens a notice rather than the viewer, and the desktop is reached through `More` rather
     than chosen as the bar's source; both are named next.
  - **Progress (2026-12-02, M8's remote viewer): a desktop photograph opens on the phone's black field, with its source named.**
The previous entry's next step. A tap on a desktop row is now `Action::OpenRemotePhoto(id)`, and the host turns
that row into `UiState::phone_remote_photo: Option<RemoteView>`: the row's id, name, pixel size and preview, plus
its one-based place in the desktop's *whole filtered* library (`page.offset + index + 1` of `page.total`), so the
strip counts the way the shelf's header does rather than restarting at each page. The viewer reuses the local
viewer's language — black field, fitted frame, glass `Back` pill — and keeps its 64-point top strip up on every
frame instead of the local three-second hide, because a remote photograph has no Info sheet or filmstrip to bring
it back. The strip names the file, `Paired with <host>:<port>` and `{position} of {total}`; its `Back` is labelled
`Desktop library` and clears only the viewer, returning to the shelf page held underneath with no refetch. The
system back does the same before it leaves the shelf. While the viewer is up the shelf is not painted at all, so
its rows are not reachable in the accessibility tree under the photograph.

`apps/sortlens-mobile/src/send.rs` reads the preview over the same pinned, paired wire as the page:
`read_preview` starts one `sortlens-preview` worker for `GET /thumb/<id>/<edge>` with
`PREVIEW_EDGE = sortlens_thumbs::DETAIL` (1024, the largest edge the desktop serves, so a camera original never
travels to fill a 402-point screen), `poll_preview` returns the row and its bytes or the row and its reason,
`reading_preview` keeps the loading sentence repainted, and `clear_shelf`/`forget` drop the preview with the page. The host decodes the bytes with
`sortlens_thumbs::decode_image` and uploads `preview-<id>`; a decode refusal is the same sentence as the wire's
refusal. `UiState::remote_preview(id, answer)` drops an answer whose id is no longer the open row, so a slow read
for a photograph the person has left cannot paint on the next one. Public pieces: `RemoteView`,
`UiState::open_remote_photo`, `UiState::remote_preview`, `PREVIEW_EDGE`, `DesktopLink::read_preview`/
`poll_preview`/`reading_preview`. The new refusal sentence
`The desktop's photo could not be opened: {error}` has rows in all six translated catalogues. Tests:
`a_desktop_photo_opens_the_phones_viewer_and_back_returns_to_its_shelf` (the tap is `OpenRemotePhoto(8)`, the view
holds row 22 of 412, no local tab bar survives, the strip names the source and count, a refused preview is a
sentence and does not close the viewer, a late answer for row 8 is dropped from row 9, and both the strip's back
and the system back return to the shelf's `21 of 412` before a second back leaves it) and
`the_phone_reads_a_desktop_photo_at_the_viewers_edge` (a stub desktop sees `/thumb/9/1024` and `/thumb/10/1024`
under the paired token, the first answers bytes untouched, the second is a 404 carried as a sentence, and
`PREVIEW_EDGE` is the desktop's detail tier). `cargo test -p sortlens-ui` (379) and `cargo test -p
sortlens-mobile` (92) pass; `cargo xtask ci` (fmt, clippy, every test, layers, roots, assets, fonts) and `cargo
xtask docs` pass, and `cargo xtask mobile` passes with `ANDROID_NDK_HOME` naming NDK 26.3. Without that variable
the gate fails in `cc-rs` looking for `aarch64-linux-android-clang`, which is the host's missing NDK path rather
than this slice; with it, both the iOS and Android checks finish. No simulator, device or screenshot run was taken:
the viewer is covered by the shell's frame harness. Not done here: the desktop is still reached through `More`
rather than chosen as the bar's source, and the on-device pass still needs a person and an unlocked phone.
- [ ] **M9 — Server actions and transfer.** After M8, implement reference-backed remote rating/flagging/culling, multi-server permissions, offline/queued edits and conflict policy; preserve the existing resumable, integrity-checked upload and make keep/remove after acknowledgement explicit. Test interrupted uploads, duplicates, authorization, concurrent edits, retries, re-pair/revoke and no data loss. Clearly distinguish local Photos, cached previews and authoritative server files.
  - **Amended 2026-12-04 (SL-J11):** remote writes are SL-J11's phase 5, built on the shipped allow-list and `pending.rs` (held edits, reconciled on `StaleRevision`), with a remote cull staged only and a server-side delete behind its own scope, count-and-destination confirmation, audit entry and undo receipt. Upload dedupe is phase 6 on content identity; the authoritative-copy distinction above is the same rule those phases implement.
- [ ] **M10 — Replacement readiness.** Complete the M0 parity matrix; migrate only verified settings/data with a reversible upgrade plan; retain an independent rollback/export path, never overwrite an existing app/data without understanding bundle ID implications. Add repeatable signing, device testing and release packaging; record personal-team limitations, distribution requirements and owner decisions. Run project CI, snapshots, applicable screenshot/mobile/security checks and manual real-iPhone flows, then run an independently observed acceptance pass. Do not claim release readiness until failures and blockers are reported.

**Progress (2026-12-02, M8's remote source).** The paired desktop became a source of the phone's bar
rather than a row under `More` (Decision 6, M8). `PhoneTab::Desktop` is offered only while `send.paired`,
so an unpaired phone shows four destinations and no door onto nothing; the bar's column count follows the
list, and the desktop screen now keeps the bar up instead of standing the shell down. `frame_chrome` takes
the side panels out of the standing frame for the shelf, while the shelf itself keeps its own header (the
`This phone's library` back) and its body. Choosing a local tab clears `phone_shelf`; choosing the desktop
tab sets it and asks for a page only when none is held, so returning to a kept page does not move the rows.
The shelf's first unanswered frame now paints only `Loading desktop photos…` and no longer the empty
sentence, which it used to paint beside it. Proven by `the_paired_desktop_is_one_of_the_phone_bars_sources`
(unpaired has no tab; the paired tab pushes `SendBrowse`; the frame speaks `This phone's library` and the
loading sentence; tapping `Library` leaves the shelf and shows `All Photos`; a held page is not re-read; the
system back leaves it; forgetting the pairing removes the tab), with the earlier shelf and viewer tests
updated to the bar staying up. `cargo test -p sortlens-ui --lib` passes (380).

**Progress (2026-12-02, M8's remote query and layout).** The desktop's shelf now reads with the phone's
own question. `Client::page_filtered` sends `library.page` with the grid's `Filter` and `Sort` beside
`offset`/`limit`; `Client::page` is the unfiltered wrapper the loopback harness still uses. `UiState::remote_filter`
is the portable half of `UiState::filter` — text, rating/label/flag, tags and tag mode, kind, edited,
recency and missing/include-missing — while the phone's `root`, `folder`, `collection` and `ids` are cleared,
because they name this phone's catalog, would filter every row away on the desktop, and would tell it how
this phone orders its files. `DesktopLink::read_page` carries the query, remembers it with the page, and drops
the held rows when a read asks a different question; `page_matches` lets the host return to a held page
without a second read but re-read after a filter or a sort change. The shelf's fixed two-column `egui::Grid`
is gone: `remote_shelf_plan` chooses the phone's square ladder (`phone_cell`, so the pinch's column count and
the density apply) or the grid's own justified packing (`justified_rows` over `RemoteRow::aspect`), and
`remote_shelf_grid` paints either with the same cell (thumbnail or initial, name over the lower edge,
`OpenRemotePhoto` on tap, `SendThumbnail` while unpainted). Proven by
`a_page_carries_the_phones_filter_and_sort` (the client sends the filter and `sort=rating` and returns the
desktop's total), `the_phone_reads_a_page_of_the_desktops_library` (the link sends `filter.text`/`min_rating`
and `sort=rating`, `page_matches` holds only for the answered query, and a new query drops the old rows),
`a_paired_device_reads_the_library_a_page_at_a_time` (the real server answers a five-star filter with one row
only after that rating is written), `the_desktops_page_carries_the_grids_filter_without_the_phones_places`
(text/rating/kind/tags/edited travel; root/folder/collection do not), `the_desktops_rows_take_the_grids_layout`
(square honours three columns; justified rows fit 402 points) and
`the_desktops_screen_paints_the_grids_column_ladder` (three captions share a row; the fourth starts below).
Gates this tick: `cargo test -p sortlens-ui --lib` (383), `cargo test -p sortlens-mobile --lib` (92),
`cargo test -p sortlens-remote --lib` (55 passed, plus one discovery test that failed once in the parallel
run and passed alone: this host has two local addresses and both hear the loopback beacon),
`cargo test -p sortlens-server --test client` (7), `cargo clippy` for the three touched crates with
`-D warnings`, and `cargo fmt --all -- --check`. Not run: `cargo xtask mobile` (no Android NDK on this
tick's PATH) and `cargo xtask screenshots` (the known font-gap baseline). No device or simulator was used:
the shelf is covered by the shell's frame harness. Still open: the on-device discovery/viewer pass, DNS/NAT
behaviour on a second network, and background sending plus Android's Keystore bridge.

**Progress (2026-12-02, M0's search audit and M5's keyword match).** The M0 audit of `(tabs)/search.tsx` (above) read
the screen's data as `useBrowse({ search: submitted })`, and the handoff's server answers that parameter as
`i.filename LIKE ? OR EXISTS (… LOWER(t_s.name) LIKE LOWER(?) …)` (`backend/app/api/browse.py` 577–594). This repository's
`Filter::text` matched only the file name and relative path, so the phone's search box — and the desktop's
search field — could not find a photograph by a word a person had tagged it with, even though the Albums
page's keyword chips are built from exactly that vocabulary. This tick changes the audit as well as the code:
the phone's Search screen was mapped to the handoff's *results* but not to its *unified* match, and that gap
is now closed at the source both surfaces read. `crates/catalog/src/query.rs`'s `Filter::matches` folds the
photo's tag list into the same case-insensitive substring test the name and path already use (substring, not
whole-word, so "sunse" finds `sunset` as it does for a name); its doc comment says so, and its one red test is
`text_matches_a_keyword_as_well_as_the_name` (a tagged photo matches `SUNSET` and the partial `unse`, an
untagged one does not). The screen-level test is
`the_phones_search_finds_a_photograph_by_its_keyword` in `crates/ui/src/shell.rs`: three disposable JPEGs
(`alpha`, `beta`, `gamma` — none of whose names holds the word), the middle one tagged `sunset`, the phone's
search screen opened with that query; it first failed with `one photograph carries the word: left 0, right 1`
and now reads `1 results for “sunset”` over `beta.jpg` alone, with `alpha.jpg` absent, and the name half
(`gamma` → `gamma.jpg`, nothing else) unchanged. The first draft of that test passed for the wrong reason —
its fixture file was *named* `sunset.jpg` — and was corrected before the fix; the red-then-green record is
the corrected version. The desktop field gains the same widen, which is the desktop's own search field and
deliberately, not a phone-only branch: one `Filter` answers both. Gates this tick: the two tests above red
then green, `cargo test -p sortlens-catalog` (110), `cargo test -p sortlens-ui --lib` (384),
`cargo test -p sortlens-engine --lib` (152), `cargo test -p sortlens-mobile --lib` (92),
`cargo test -p sortlens-server --test client` (7), clippy for the touched crates with `-D warnings`,
`cargo fmt --all -- --check`, the full `cargo xtask ci` and `cargo xtask mobile ios`. Not run: the Android half
of `cargo xtask mobile`, which fails at cc-rs looking for `aarch64-linux-android-clang` because this tick's
PATH has no NDK (the known, environment-only gap), and `cargo xtask screenshots`, the known font-gap baseline.
**Still open, by the audit:** the handoff's search is server-side with semantic (CLIP) results and a
per-card thumbnail search; the phone has neither a local index (M5) nor semantic search (M9's server work).
**Next (2026-12-02, after M9's label and keyword rung):** M8's transport is closed except for evidence a tick
cannot take alone, and M9's write surface is now fully built — ratings and flags first, then **labels and
keywords from the remote viewer** (both in the progress below), all under the same `annotate` scope and the
same changed-count proof. The next slice is M0's remaining handoff audit — the data model, settings storage
and migration path — unless a person and an unlocked paired phone arrive first for the on-device
discovery/viewer pass. NAT traversal without a VPN is out of scope, and background sending plus Android's
Keystore bridge follow only after their host decisions.

**Progress (2026-12-02, M8's named second-network route).** The previous entry left DNS/NAT
behaviour open. The audit of the handoff's own route is source reading of `docs/MOBILE_TAILSCALE.md`:
the reference exposes its backend with `tailscale serve --bg https / http://127.0.0.1:8000`, so
Tailscale terminates TLS with a tailnet certificate and proxies plaintext to the loopback API, while
a username/password login issues a 30–90-day bearer token. That route cannot be adopted as-is here:
this phone pins the server's self-minted certificate and refuses every other identity before a
request byte is written, so a third-party TLS terminator answering with its own certificate is
exactly the case `ClientError::Identity` exists to refuse. The equivalent is the pinned TLS server
reached at its private or VPN address — a tailnet `100.x` address or a LAN address, with
`--announce` only useful on the same segment — never a port forward. NAT traversal across a router
without a VPN is **not** implemented and is not a goal: the discovery beacon is a UDP broadcast that
does not cross a router, and forwarding the port is forbidden by the plan's security constraint.
The limit is recorded rather than claimed as parity.

What this tick changed is the name half. `crates/remote/src/client.rs` gained `connect(addr,
timeout)`: it resolves the typed host with `to_socket_addrs`, tries every address the system returns
with `TcpStream::connect_timeout` (the transport's own 15-second timeout now bounds the connect as
it already bounded reads and writes), and returns the first that accepts, so a name with an IPv6 and
an IPv4 address or a round-robin record is walked rather than sent only to the first candidate. A
name the system cannot resolve is `ClientError::Address { host }`, whose sentence names the desktop —
"the desktop's name “<host>” could not be found on this network" — instead of passing the resolver's
"failed to lookup address information…" through as a connection refusal. The name never authorises
anything: `TlsTransport` resolves through the same helper and the pinned digest still decides trust,
so the connection test, pairing, the shelf's pages, thumbnails and the preview all reached by name get
one behaviour and one sentence. Tests, red first: with the old mapping restored the unit test failed
with `Connection("failed to lookup address information: nodename nor servname provided, or not
known")`; `a_desktop_name_that_cannot_be_resolved_is_its_own_sentence` now reads the typed host
without its port and the network sentence. `a_pinned_desktop_is_reached_by_name_not_only_by_its_typed_address`
(`apps/sortlens-server/tests/tls.rs`) runs the real server, pairs and snapshots by
`localhost:<port>` and by `127.0.0.1:<port>`, sees the same library both ways, and refuses the same
name when it presents an identity that was not pinned.

Gates, all exit 0: the two tests above; `cargo test -p sortlens-remote -p sortlens-mobile --lib`
(57 remote and 92 phone tests); `cargo test -p sortlens-server --test tls` (6); clippy for the touched
crates with `-D warnings`; `cargo fmt --all -- --check`; and the full `cargo xtask ci` (workspace
clippy and tests plus the layering, roots, assets, fonts, version, attribution, a11y, docs, templates
and workflows checks). Not run: the on-device pass (`xcrun devicectl list devices` still reports both
physical iPhones `unavailable` on 2026-12-02, while the iPhone 17 simulator is booted),
`cargo xtask mobile android` without an NDK, and `cargo xtask screenshots` (the known font-gap
baseline). **Next:** the on-device pass when a person and an unlocked paired phone are available;
otherwise M9's remaining write surface — labels and keywords from the remote viewer, the same `annotate`
scope and the same changed-count rule — because M9's first rung (rating and flags) landed later on
2026-12-02 and M8's transport is closed except for that on-device evidence. Android's Keystore bridge
still waits for an Android host project.

**Progress (2026-12-02, M9's first rung: remote rating and flags).** The phone's remote viewer now writes a
rating and a pick/reject mark back to the paired desktop through the token's `annotate` scope, and the
viewer paints the desktop's answer rather than the tap. The wire is the registry's own pair of one-row
writes, not a second API: `crates/remote/src/client.rs` gained `Client::rate(id, stars)` and
`Client::flag(id, flag)`, which send `photo.rate`/`photo.flag` with a one-element `ids`, clamp stars to the
engine's 0–5 ceiling (`MAX_STARS`), and return the answer's `changed` count. An answer with no count is a
refusal, and a count of zero is a refusal too: the desktop changed nothing, so the row the phone showed is
not the row the desktop holds and no state is painted over it. `photo.rate`/`photo.flag` were already
allow-listed under `Permission::Annotate`, so no scope table or pairing default moved.
`apps/sortlens-mobile/src/send.rs` gained one annotation worker and `AnnotationWrite { Rated, Flagged }`:
`write_rating`/`write_flag` run the call on the paired wire (the same address, token and pinned digest as
the page and the preview), `poll_annotation` hands the host the row, the fact asked for and the answer, and
a stored answer moves the held `RemotePage` row in place so the shelf shows the new state on the way back.
One write is in flight at a time, and a second tap while the desktop is answering is ignored.

In `crates/ui/src/shell.rs`, `Action::RateRemote(id, stars)` and `Action::FlagRemote(id, flag)` carry the
bar's taps; `RemoteView` gained `rating`, `flag`, `saving` and `save_error`; `remote_annotation_started`
marks the write and `remote_saved` applies one of `RemoteSaved::{Rated, Flagged, Refused}` to the viewer and
the shelf row. The viewer's glass bar carries the handoff's Favorite toggle (5 stars, and the same star
again clears to 0, exactly as `ios-app/app/viewer.tsx`'s `toggleFavorite` does) beside the phone's own Pick
and Reject; the active mark's button becomes `Unflag` and clears. While a write is in flight the bar says
`Saving on the desktop…` and its buttons stop asking; a refusal paints
`The desktop could not save this change: {error}` above the bar and leaves the row as the desktop holds it.
All three controls are accessibility buttons named `Favorite`/`Unfavorite`, `Pick`/`Unflag` and
`Reject`/`Unflag`. `apps/sortlens-mobile/src/lib.rs` starts the link write after the shell marks it in
flight and polls the answer in its frame loop beside `poll_preview`, and the desktop host answers the
two phone-only actions with the same "is the phone app's" notice the other remote actions get. Six catalogues (`ar`, `ja`, `ko`, `th`,
`vi`, `zh-TW`) gained the two sentences, the link's zero-change reason and the bar's `Unflag` label.

Tests, red first: `a_remote_rating_and_flag_are_one_row_under_the_tokens_scope` (`crates/remote`) was
written before `rate`/`flag` existed and failed to compile; once implemented it exposed that the call
answer is wrapped in `{ ok, result }`, so the fixture was corrected and the test then proved the two
registry methods, the one-row `ids`, the wire flag spelling, the refusal sentence and the no-count
refusal. `the_remote_viewer_stores_a_favorite_and_a_flag_through_the_paired_scope` (`crates/ui`) was
written before the actions and the bar existed; it now taps Favorite, sees `RateRemote(7, 5)` and
`Saving on the desktop…`, confirms the answer flips the button to Unfavorite and a second tap asks for
nothing, clears with `RateRemote(7, 0)`, toggles Pick and Unflag, opens an already-picked row as Unflag,
and paints a refusal while the row stays put. `a_remote_rating_and_flag_are_writes_the_desktop_confirms`
(`apps/sortlens-mobile`) runs a fake API server: it checks the bearer token on the wire, the
`photo.rate`/`photo.flag` bodies and `changed`, the stored row's new rating and flag, and that a zero
count is an error with no row change.

Gates this tick: the three tests above; the full remote/ui/mobile suites (58, 385 and 93 tests); clippy
for the touched crates with `-D warnings`; `cargo fmt --all -- --check`; and the full `cargo xtask ci`,
whose workspace clippy caught the desktop host's exhaustive match and now has it answer the two
phone-only actions rather than fail to build. Not run: the on-device pass (`xcrun devicectl list devices`
still reports both physical iPhones `unavailable` on 2026-12-02), `cargo xtask mobile android` without an
NDK, and `cargo xtask screenshots` (the known font-gap baseline). **Next:** the on-device pass when a person
and an unlocked paired phone are available; otherwise M9's remaining write surface — labels and keywords
from the remote viewer, which use the same `annotate` scope and the same changed-count rule — or M0's
remaining handoff data-model audit, whichever the handoff ranks first.


**Progress (2026-12-02, M9's label and keyword rung).** The remote viewer now writes the colour label and
the keywords, the last of M9's write surface, and the desktop's own registry calls carry them:
`photo.label` with one row and the colour's lowercase id (or `null` to clear), `photo.keyword` with one row,
the word and `add` true/false to add or remove. Both were already allow-listed under `Permission::Annotate`,
so the pairing scope did not move, and both use the same trust rule as the rating and the flag: the answer's
`changed` count is the proof, a missing count is a refusal and a zero count is a refusal because the desktop
changed nothing. `photo.label`/`photo.keyword` go through the same `changed_from_result` as the first rung, and
an empty or whitespace-only keyword is not a write at all (`Ok(0)`, no request).

Reading came first because the viewer had no labels on the wire to show: `crates/remote/src/client.rs`'s
`RemotePhoto` gained `label: Option<ColorLabel>` and `tags: Vec<String>`, parsed from the page rows
`library.page` already serialized (`ColorLabel` is serde-lowercase in the catalog, so the parser maps the id
back with `ColorLabel::ALL`, and an unknown colour is no label rather than a broken row). The narrow client is
what needed widening; the server did not change. `apps/sortlens-mobile/src/send.rs` made
`AnnotationWrite` a `Debug, Clone, PartialEq, Eq` enum with `Labelled(Option<ColorLabel>)` and
`Keyword(String, bool)` beside `Rated`/`Flagged`, gained `write_label`/`write_keyword`, and the one annotation
worker now clones the fact it will match against because a keyword carries a `String`; a stored answer moves
the held `RemotePage` row in place (the label, a keyword pushed once, or the removed word filtered out) so the
shelf shows the new state on the way back.

In `crates/ui/src/shell.rs` the viewer's glass bar grew a fourth control, `Info`, beside Favorite, Pick and
Reject (positions now `±1.5`/`±0.5` of 34 pt in a 250-pt bar, each target still 44 pt), and that button is
the whole navigational surface of the rung: the handoff's one-overflow pattern, because a phone bar with six
colour chips on it is not a bar. `Action::LabelRemote(id, Option<ColorLabel>)`,
`Action::KeywordRemote(id, String, bool)` and `Action::RemoteInfo` carry it. `RemoteRow`/`RemoteView` gained
`label` and `tags`; `RemoteSaved` gained `Labelled`/`Keyword`; `UiState` gained `phone_remote_info`,
`remote_tag_input` and `remote_tag_focus`; `remote_label()`, `remote_keywords()`, `remote_info_open()` and
`remote_info_toggle()` are the state's own answers. `phone_remote_info_page` paints the page with
`dialog_page` (so it is modal, opaque and the only thing in the tree while it is up) from `phone_remote_page`
after the bar: a `Labels` group of chips — `None` then the five colours, the row's own colour active and a tap
on the active one asking for `None` — and a `Keywords` group of `{tag} ×` chips plus a text field with `Add`
and the keyboard's Enter. Every chip is a named accessibility button (`Info`, the colour words, `None`, each
keyword) and the page keeps the desktop's state while a write is in flight, saying `Saving on the desktop…`,
and a refusal says `The desktop could not save this change: {error}`. Back and Escape close the page before the
photograph: the `phone_remote_info` branch was added ahead of the `phone_remote_photo` one. The mobile host
answers the three new actions after `remote_annotation_started` guards the one-in-flight rule, and the desktop
host answers them with the phone-only notice it gives the other remote actions.

Tests, red first. `a_remote_label_and_keyword_are_one_row_under_the_tokens_scope` (`crates/remote`) was written
before `label`/`keyword` existed and did not compile; it now proves the two methods, the one-row `ids`, the
lowercase colour words, the `null` that clears, the keyword's `tag`/`add`, and that a blank keyword never
reaches the wire. The page fixture gained `"label": "purple"` and `"tags": ["dunes", "shore"]`, so
`a_page_of_the_desktop_library_reads_into_rows_a_phone_can_paint` now fails if the parser drops either.
`a_remote_label_and_keyword_are_writes_the_desktop_confirms` (`apps/sortlens-mobile`) runs a fake API server
and checks the bearer token, the `photo.label`/`photo.keyword` bodies, the stored row's label, the added word
and the removed one. `the_remote_viewer_labels_and_keywords_through_the_paired_scope` (`crates/ui`) taps the
bar's `Info` button (found by its accessibility name, as the other bar tests do), sees `Labels` and `Keywords`
on the page, taps `Green` and asserts the tap paints nothing until `RemoteSaved::Labelled` arrives, taps the
now-active `Green` and asserts it asks for `None`, removes the `dunes` chip, types `shoreline` and presses
`Add`, and finally presses back once to prove the page closes while the photograph stays open. Six catalogues
already held `Labels`, `Keywords`, `Info`, the five colour words, `No keywords yet.`, `Add`, `Add keyword`
and `Remove keyword from this photo`, so no catalogue changed this tick.

Gates this tick: the four tests above; the full `sortlens-remote`, `sortlens-mobile` and `sortlens-ui` suites
(59, 94 and 386 tests); `cargo fmt --all`. Full `cargo xtask ci`: exit 0 (fmt, workspace clippy `-D warnings`,
workspace tests, and the layers/roots/assets/fonts/version/attribution/a11y/docs/templates/workflows checks).
`cargo xtask ios sim` also built, installed and launched the host on the booted iPhone 17 simulator (pid 43585,
newest report line `foreground`).
Not run: the on-device pass (`xcrun devicectl list devices` still reports both physical iPhones `unavailable` on
2026-12-02), `cargo xtask mobile android` without an NDK, and `cargo xtask screenshots` (the known font-gap
baseline). **Next:** M9's write surface is closed except for the on-device evidence, so the next slice is M0's
remaining handoff data-model audit unless the on-device pass becomes possible first.

**Progress (2026-12-02, M0's data-model audit, and the page a phone keeps).** The audit read the handoff's
backend data model, its write APIs and its settings storage (the M0 bullet above), and it named the one gap
this tick could close without a schema decision: the reference keeps every answered browse window on the phone
itself (`ios-app/src/hooks/useBrowse.ts` — 180 rows, eight questions, folder, path, GPS, camera facts and
keywords stripped), while this build kept the paired desktop's page in memory only, so a launch in a tunnel
opened onto an empty shelf. `apps/sortlens-mobile/src/page_cache.rs` writes the answered first page to
`Cache/remote-page.json` under the app's data folder — at most 180 rows, keyed by the desktop's host and port,
the filter and the order, holding no token, no path and no photograph — and `DesktopLink::poll_page` writes it
on every landed first page and, when a read fails with nothing held and the kept page answers the same
question, paints those rows under the existing refusal sentence (`The desktop's library could not be read:
{error}`). The sentence stays on screen above the rows, so a kept page is never mistaken for this launch's
answer; a kept page for another question, port or address is not painted; `forget` removes the file with the
token; a torn file reads as no snapshot; and a link built without a cache path behaves exactly as before.
`crates/remote/src/client.rs`'s `RemotePage`/`RemotePhoto` gained serde so the page survives a launch without a
second wire format. Tests: `a_page_the_phone_read_once_is_still_on_the_shelf_after_a_relaunch`
(`apps/sortlens-mobile`) reads a page from a fake desktop, drops it, reopens against the closed port and asserts
the kept rows and the refusal sentence, then that another question, another address and a forgotten pairing
paint nothing; `page_cache::tests` holds the round-trip and identity, the damaged-file case, the absence of
credentials and paths, and the 180-row bound. Gates this tick: `cargo fmt --all`, `cargo clippy -p
sortlens-mobile -p sortlens-remote --all-targets -- -D warnings`, and the full `cargo xtask ci` (exit 0:
fmt, workspace clippy `-D warnings`, workspace tests — `sortlens-mobile` 99, `sortlens-remote` 59 — and the
layers/roots/assets/fonts/version/attribution/a11y/docs/templates/workflows checks). Not run: the on-device
pass (both physical iPhones `unavailable` on 2026-12-02), `cargo xtask mobile android` without an NDK, and
`cargo xtask screenshots` (the known font-gap baseline).

**Progress (2026-12-02, M10's reversible local-data clear).** The settings audit named the reference's
`clearLocalAppData` (`ios-app/src/utils/clearLocalAppData.ts`): it wipes eight AsyncStorage keys — recent
searches, the grid view, the slideshow's still interval and Ken Burns choice, auto-upload mode, album and
cursor, and pending photo deletes — the image memory and disk caches and the FileSystem cache, keeps the
appearance preference, then logs out by deleting `sortlens_auth_token` while keeping `sortlens_base_url`
(`ios-app/src/auth/AuthContext.tsx`). This tick ships the portable half as Settings → This phone →
`Clear cache & local data`, phone-only, behind the destructive question the reference's
`ViewOptionsSheet.tsx` alert asks: `You will be unpaired from the desktop. Your library and photos are not
touched.` The answer is `Action::ClearLocalData`; the host owns every file, so
`apps/sortlens-mobile/src/lib.rs` calls `DesktopLink::forget` (bearer token, pinned digest and the kept
remote page), `save_link`, `prefs::clear_local_data` and a flush, then clears the thumbnail store with
`sortlens_thumbs::Cache::clear` — the `.rgba` bucket tree, not the library's imported derivatives — and the
import cursor, and resets the live shell to defaults. The appearance survives, as the reference's key list
says; so does the installation id, which is the name this installation pairs under rather than device-local
data. `prefs::clear_local_data` keeps `appearance.theme` and `install` and clears searches, sort, density,
layout, motion and the desktop address/device. The grid count is written as `0` rather than an absent key:
the settings document cannot represent `None`, so the writer would leave the old pinch in place, while
`PhonePrefs::apply` reads `0` as the width's own count — the fresh-grid answer. The confirmation's answer
button says `Clear`, the reference's verb, instead of repeating the question. The shell gained
`settings_scroll` so a host with no thumb can bring the row above the viewport's bottom edge instead of
simulating a drag; the row itself is a full-width 44-point button. The desktop host answers the action with
no work, because the row is never painted there. Tests, red first:
`clearing_the_local_data_forgets_the_searches_the_grid_and_the_desktop` (`apps/sortlens-mobile`, written
before `clear_local_data`) proves the keep/clear split, the `0` sentinel, the reopened file and the applied
shell; `clearing_the_phones_local_data_asks_first_and_raises_the_hosts_action` (`crates/ui`) opens
Settings, scrolls to the row, proves the tap raises no action until Clear, sees the question, presses Clear
and gets `Action::ClearLocalData` with the confirmation closed. Seven catalogue rows (the section label, its
note, the row and its hint, the question, its body and the host's notice) were added to all six catalogues;
`Clear` already existed, so the reference's verb reuses it. Gates this tick: `cargo fmt --all`;
`cargo test -p sortlens-mobile --lib` (100); `cargo test -p sortlens-ui --lib` (387);
`cargo test -p sortlens-ui --lib catalogs_load_and_routed_keys_have_rows`; `cargo clippy -p sortlens-ui -p
sortlens-mobile -p sortlens --all-targets -- -D warnings`; and full `cargo xtask ci` (exit 0: fmt, workspace
clippy, workspace tests, and the layers/roots/assets/fonts/version/attribution/a11y/docs/templates/workflows
checks). Not run: the on-device pass (both physical iPhones `unavailable` on 2026-12-02), `cargo xtask mobile
android` without an NDK, and `cargo xtask screenshots` (the known font-gap baseline).
**Progress (2026-12-02, M2's viewer, slice 12: a landscape phone keeps the viewer, and its chrome fits).**
The handoff's viewer has a landscape rule this shell had no answer for: `viewer.tsx` calls
`fitLandscapeChrome` (85–140) whenever `isLandscape`, starting the corner control at
`round(screenHeight * 0.09)` and the filmstrip thumb at `round(screenHeight * 0.1)` (clamped 30–40 and
30–44), then giving two points back up to sixteen times until both bands and a 72-point date line fit the
short edge, with the pill `button + 28` wide and the thumb sizes `film` / `round(film * 42 / 52)`.
Reading it exposed a worse fault than the fit: this shell measured `narrow` from width alone against
`NARROW_BELOW = 600` (`crates/ui/src/shell.rs`), so an 874×402 landscape phone was not a phone at all —
the desktop detail panel painted instead of the viewer, and the one control the viewer owns was
unreachable. `show` now treats a host that reports a bottom inset (the home indicator, which survives
rotation and which the desktop host never reports) as a phone at any width; the portrait path is
unchanged. The fit itself is `ChromeLayout` + `chrome_layout(width, height)`: the portrait phone keeps
its shipped 64-point strip, 66-point filmstrip, 36-point pill, 40-point overflow and 52-point active
thumb, and a landscape field takes the handoff's fit — the top band 8 + max(button + 6, 52), the
filmstrip band film + 8, the pill `button - 4` tall, the overflow the `button` circle, the thumbs `film`
and `round(film * 42 / 52)`, and a date room of `width - 40 - (button + 28) - button` floored at 32, which
the caption's truncation now honours instead of the portrait strip's width. The test harness grew
`phone_frame_in(ctx, state, engine, thumbs, screen, content, time, events)` out of `phone_frame_at`, so a
frame can be a landscape screen with the side insets carved out of its content rect. Test, red first:
`the_phones_viewer_chrome_fits_a_landscape_frame` (`crates/ui`) measured the desktop panel and no
`Back to the grid` on the 874×402 frame, and now proves the portrait sizes are untouched (36/40/52),
the landscape 402-point short edge gives a 32-point pill, a 36-point overflow, a 40-point thumb in a
48-point filmstrip and a 60-point top band, the position still reads `1 of 3`, and a tap on
`IMG_0002.jpg` pages to `2 of 3`. Gates this tick: `cargo fmt --all`; `cargo test -p sortlens-ui --lib`
(388); `cargo clippy -p sortlens-ui --all-targets -- -D warnings`; and full `cargo xtask ci` (exit 0).
Not run: the on-device landscape pass (both physical iPhones `unavailable` on 2026-12-02), `cargo xtask
mobile android` without an NDK, and `cargo xtask screenshots` (the known font-gap baseline). Next after
the on-device pass: M10's remaining evidence rows.


**Progress (2026-12-02, M9's pending writes: a change the desktop cannot take is held, not lost).**
M9's unchecked box was offline editing. The reference app has no annotation queue at all — its only pending
list is `sortlens_pending_photo_deletes` in `clearLocalAppData.ts`, a record of what it has already deleted — so
this is the plan's own M9 requirement rather than a port: a phone in a tunnel must not lose a tap, and must
not paint a change the desktop never stored. `apps/sortlens-mobile/src/pending.rs` (new) is the queue:
`AnnotationWrite` moved there so a held edit and a fresh one are one value, `Edit { id, kind }` with
`same_fact` (two ratings are one fact; a rating and a keyword are not), `Snapshot { host, port, edits }` bounded
at `MAX_EDITS = 32` by dropping the oldest, and `save`/`load` over `Cache/remote-edits.json` — a temp file and a
rename, no token and no photograph, a torn file reading as no snapshot, the same discipline as the page cache.
`send.rs` now separates what the desktop did from what the wire could not do: `AnnotationFailure::{Held, Refused}`
classifies `ClientError::Connection` and `ClientError::Address` as *unreachable* (held and retried) and every other
answer — a denied scope, a zero changed count, an identity that does not match the pin — as the desktop's own
refusal (never queued). A fresh tap while a write is in flight, or while anything is held, joins the queue instead
of overtaking it, and a second tap on the same fact replaces the held one rather than queueing twice, so three taps
on one star mean one star and two edits to one row keep their order. The queue is flushed by the desktop coming
back rather than by a timer: a landed page, a landed preview, or a stored write is the cue, and the head of the
queue is then tried with `queued: true`, so a write that fails again goes back to the front where it was instead of
behind newer taps. `with_page_cache` loads the queue beside the page only when `answers(host, port)` holds — a
queue for another desktop is another library's row ids — `forget` and a re-pairing to a different desktop clear it
with the token, and the queue is re-written after every change so the OS ending the process costs nothing.
The shell gained `RemoteSaved::Held` and `RemoteView::held`: the row keeps the desktop's last known state (it does not
move on the tap), the bar says `Waiting for the desktop…` in place of `Saving on the desktop…` in both the portrait
strip and the landscape fit, and a stored answer clears it and moves the row. A tap that cannot be queued at all
(pairing unknown, or the queue full at 32) answers `Refused` with its own sentence rather than silently doing nothing.
Files: `apps/sortlens-mobile/src/pending.rs` (new), `send.rs`, `lib.rs` (`remote_answered`, the four action arms,
the poll's outcome mapping, a blank keyword is not a write), `crates/ui/src/shell.rs`, and the two new sentences in
all six catalogues. Tests, red first: `a_change_the_desktop_cannot_take_is_held_and_goes_when_it_answers` failed on
`left: Refused("could not reach the server: the answer had no header terminator") / right: Held` and now proves a
first write against a closing socket is `Held`, that the held fact (not just its row) is on disk, that a relaunch
still holds it, that a page that lands while the change is held leaves the row on the desktop's own 2 stars, that
the retry is the held fact (`photo.rate` again, never a new tap), that the row then moves to 5 and the file says the
queue is spent; `a_held_change_says_the_phone_is_waiting_instead_of_moving_the_row` covers the shell's sentence and
the unmoved row; `pending::tests` covers the round trip, the torn file, the 32-edit bound and same-fact replacement.
Gates this tick: `cargo fmt --all`; `cargo test -p sortlens-mobile --lib` (105); `cargo test -p sortlens-ui --lib`
(389, including `catalogs_load_and_routed_keys_have_rows`); `cargo clippy -p sortlens-ui -p sortlens-mobile
--all-targets -- -D warnings`; and `cargo xtask mobile ios`. Full `cargo xtask ci` is **not green**, for a reason
outside this slice: it stops on `crates/remote`'s
`discovery::tests::a_listening_phone_hears_the_desktop_that_announced_itself`, which fails identically in a clean
`HEAD` worktree on this machine — the announcer's broadcast is heard on `lo` and on `en0`, so one beacon becomes two
`Found` rows (`127.0.0.1` and `192.168.0.175`) and the test's `found.len() == 1` fails; fmt, workspace clippy and the
workspace tests before it are green, and the docs/templates/workflows checks behind the failing test did not run.
Not run: the on-device pass (both physical iPhones `unavailable` on 2026-12-02), `cargo xtask mobile android`
without an NDK, and `cargo xtask screenshots` (the known font-gap baseline). Next: that duplicate — collapse an
announcement by what was said rather than by which local interface heard it, and make the test
interface-independent — then M10's feature-comparison claim check or the on-device pass when a phone is available.

**Progress (2026-12-02, M8's discovery: one announcement is one row, whichever interface heard it).**
The previous tick's block above left the full gate red on a defect in the shipped discovery, not in a test: a
`--announce` desktop sends its beacon to the broadcast address and to loopback, so on a machine with a
wired or Wi-Fi interface up, the phone's one socket hears the same announcement twice — once from
`127.0.0.1` and once from the interface's address — and `Finder::read` (`crates/remote/src/discovery.rs`)
collapsed only identical `Found` values, address included, so the pairing form listed the same desktop
twice. Reproduced first: `cargo test -p sortlens-remote
a_listening_phone_hears_the_desktop_that_announced_itself` failed on `left: 2, right: 1` with `Found { host:
127.0.0.1, … }` and `Found { host: 192.168.0.175, … }` carrying one beacon. The collapse is now keyed on what
was said — the parsed `Beacon` — rather than on which address heard it, and when the copies disagree only
about their source the loopback copy replaces the interface one, because that is the address a simulator or
a test on the same machine can reach while a phone only ever receives the interface that reaches it. The
test now asserts the one-row property before it indexes, so it holds on a host with one interface or
several instead of depending on how many this machine has up. Files: `crates/remote/src/discovery.rs` (the
`read` collapse and its doc, the test's assertion order). The phone's half is unchanged: `send.rs` maps
`Finder` rows straight to `SendCandidate`s, so it benefits without an edit, and the beacon still carries no
token, path or file name. Gates this tick: `cargo test -p sortlens-remote discovery::` (3 passed, green after
the change and red before it); the full `cargo xtask ci` (exit 0: fmt, workspace clippy, workspace tests and
doc-tests, and the layers/roots/assets/fonts/version/attribution/a11y/docs/templates/workflows checks); and
`cargo xtask mobile` for both phone targets (exit 0, run with `ANDROID_NDK_HOME` set to the installed NDK
26.3.11579264). `cargo xtask deny` did not complete: the local advisory-database cache under
`.toolchain/cargo/advisory-dbs` contains an AppleDouble `._RUSTSEC-2026-0625.md` that cargo-deny fails to
parse as UTF-8, so the failure is in this machine's cache rather than in the dependency graph, and the cache
was left untouched. Not run: the on-device discovery pass (it needs a person and an unlocked paired phone)
and `cargo xtask screenshots` (the known font-gap baseline). Next: M10's feature-comparison claim check, or
the on-device pass when a phone is available.

**Progress (2026-12-02, M10's feature-comparison claim check).** The handoff's `docs/feature-comparison.md`
was the last unaudited surface named in the evidence section above (line 445), and this tick read its 69
lines and checked the Sortlens column, row by row, against this repository instead of repeating it. It is
the vendor's claim sheet for the old app: 21 capability rows plus the eight "Where Sortlens differs most"
bullets. Twelve rows are backed by this build, two are partial, five are unsupported, and two are honest
absences that the handoff marks `❌` too. Evidence, not inference:

| Handoff claim | This build's evidence | Verdict |
| --- | --- | --- |
| Remote library access from computer | No browser surface; remote reading is the paired phone's shelf and viewer over the pinned TLS wire (`apps/sortlens-mobile`, `crates/remote`) | unsupported as written (different surface) |
| Browser / web app | "No web or browser application is built, and none is planned" (`docs/ROADMAP.md`, SL-J10) | unsupported by decision |
| Android app `❌` | `cargo xtask mobile android` builds the cargo-apk target; no store app is claimed | as written |
| iOS app `⚠️` in development | `apps/sortlens-mobile`, `cargo xtask mobile ios` / `ios device` | backed |
| Desktop app | `apps/sortlens` (egui) | backed |
| Existing folders / local disk | root volumes in `crates/engine` (`root_volumes`) and the catalog index | backed |
| Auto mobile upload to a selected album | "Send to desktop" is a manual run (`apps/sortlens-mobile/src/send.rs`), resumable and held when the desktop is away; there is no capture-side automatic upload, and no remote collection write exists for an album picker | unsupported |
| Albums / collections | `crates/catalog::Collection`, the phone's Albums page and grid scoping | backed |
| Tags / metadata tagging | catalog tags and keywords, XMP sidecars (`crates/sidecar`) | backed |
| Search by file / metadata | `Filter::text` matches name, path and keyword (`crates/catalog/src/query.rs`) | backed |
| Geolocation / map view | `crates/geo` (gazetteer, deterministic clustering, shipped land) and the phone's Places map | backed |
| Timeline / date browsing | M4's Years/Months/Days buckets, 36-point headings and the scrubber | backed |
| Duplicate detection | `crates/similar` perceptual hashes and near-duplicate clusters | backed |
| Blurry / quality detection | `crates/quality` focus scoring and the softest-slice review | backed |
| AI object / face recognition | `crates/ai`'s detector and CLIP-style embedder run offline on the CPU; face detection/grouping is SL-F11, deferred to M10, and there is no face code in the crate | partial |
| Local-first / offline use | no telemetry; `crates/ai` has a no-network test; held remote edits survive the process and flush when the desktop answers | backed |
| Video support | poster frames only (`crates/thumbs/src/poster.rs`); playback is an open question in `docs/FEATURES.md` and no player exists | partial |
| Sharing / public links `❌` | no share route in `apps/sortlens-server` and no share action | as written |
| Multi-user local accounts | no profiles or accounts; SL-I13 is a planned M9 profile directory, not shipped | unsupported |
| Docker install | no Dockerfile or compose file in `git ls-files`; the app ships as a native desktop bundle and phone targets | unsupported |
| Best for photographers / culling | the cull engine, swipe review and staged decisions (`crates/cull`, `crates/engine`) | backed |

The prose bullets resolve the same way: swipe culling, large-folder review, local storage with a private
remote route, staged rejects, ratings/labels/tags and duplicate/blur scanning are backed; "separate local
accounts and libraries" is not, and "iOS browsing and automatic uploads" is half backed (browsing yes,
automatic upload no). The five unsupported rows are not regressions to port: four are decisions already
taken here (no web app, no Docker packaging, profiles are M9, uploads are a manual run) and the fifth is an
owner-facing gap in the handoff's upload story. The two partial rows are recorded, not repaired: face
grouping waits on SL-F11/M10, and video stays poster-plus-metadata until playback is scheduled. M10 therefore
treats the handoff table as the old app's claim, never as this build's parity, until the owner decides which
rows the replacement should repeat. Files this tick: `docs/MOBILE_PLAN.md` and `docs/ROADMAP.md` (SL-J10).
Gates: the table's evidence paths were re-read in `docs/FEATURES.md`, the named sources and `git ls-files`;
`cargo xtask docs` (ok) and the full `cargo xtask ci` (exit 0: fmt, workspace clippy, workspace tests and the
layers/roots/assets/fonts/version/attribution/a11y/docs/templates/workflows checks) were run after the edit.
Next: M10's migration and rollback rung, or the on-device pass when a phone is available.

**Progress (2026-12-02, M10's migration and rollback rung: the rollback copy keeps no credential).** The rung's
first half is the settings upgrade path that already exists and is now measured rather than assumed.
`craft_settings` (pinned at `23acc70`) writes `schema_version`, upgrades a file one step at a time through
`Settings::migrate`, makes a store read-only when the file is newer than the build or a step fails (never
overwriting it), moves an unparsable file aside as `config.broken-<ts>.toml` and keeps the previous good
file as `config.toml.bak` before every save. This build's document is at `schema_version = 1` and has never
needed a step, so the unknown-key and hand-edit preservation is `craft-settings`'s tested contract, not
something this repo proves; what this repo could not trust was the **rollback copy**. The launch's credential
adoption (`secret::adopt`, `adopt_pin`) rewrites exactly the file an older build wrote the bearer token into,
and that rewrite refreshed `config.toml.bak` with the token still in it; a token-only upgrade (the pin is
already in the vault, or was never written) leaves that copy on disk holding the secret, so "the token no longer
lives in `config.toml`" was false for the file one directory away. Closed: the settings rewrite after a secret
moved out now also removes the two credential fields (`[desktop] token`, `tls`) from `config.toml.bak`,
leaving the person's other choices there so an older build can still be rolled back to; only a non-empty field
is rewritten over, a missing or damaged copy is left alone, and the copy is written through a `0600`
owner-only temporary that is renamed into place. The vault's `0600` fallback file now uses the same writer
rather than its second copy of it. **Checked and left alone by this slice:** `Library backup…` and
`Restore into a folder…` are painted on the phone too, because the page is the shared `settings_body`; the
phone host does not implement either (`apps/sortlens-mobile/src/lib.rs` falls through to "That is not available
on the phone yet"), while the desktop's `Action::Backup` / `Action::RestoreBackup` use the verified one-file
`Engine::export_backup` / `import_backup`. So the independent export exists on the desktop, and the phone has
no export or restore of its own — the next step is the phone half, and a restore must keep the desktop's
restore-into-a-separate-folder safety rather than write the open library. **Gaps, explicit:** Android's Keystore bridge is still absent, so its token sits in the
fallback file inside the app sandbox (unchanged by this slice); and the bundle-identity/reinstall question (what
a new bundle id sees of the old container) remains the owner's signing decision, recorded under M10 rather than
decided here. Tests (fail-then-pass): `a_token_only_upgrade_keeps_no_token_in_the_rollback_copy` and
`the_upgrades_rollback_copy_keeps_the_settings_but_not_the_secrets` failed against the previous build with the
token and `tls = "sha256:…"` printed from `config.toml.bak`, and pass now. Files: `apps/sortlens-mobile/src/secret.rs`, this doc, `docs/ROADMAP.md` (SL-J10) and `CHECKPOINT.md`.
Gates: `cargo test -p sortlens-mobile --lib` (107), `cargo clippy -p sortlens-mobile --all-targets -- -D warnings`,
`cargo fmt --all`, `cargo xtask ci` (exit 0), `cargo xtask docs` (ok) and `cargo xtask mobile` for both phone
targets (exit 0, with `ANDROID_NDK_HOME` naming NDK 26.3.11579264; Xcode 27.2 and an iPhone 17 simulator were
present). Not run: the on-device pass (it needs a person and an unlocked paired phone), `cargo xtask deny` (the
known AppleDouble advisory-cache parse failure on this machine, unchanged), and `cargo xtask screenshots` (the
known font-gap baseline; this slice paints nothing). Next: the rest of M10's replacement readiness — a phone
restore path that keeps the desktop's restore-into-a-folder safety, then repeatable signing/device testing and
release packaging — or the on-device pass when a phone is available.

**Progress (2026-12-02, M10's phone backup and restore: the archive goes to a folder of its own).** The
shared Settings page painted `Back up library…` and `Restore into a folder…` on the phone, but the host's
wildcard answered "That is not available on the phone yet": the desktop's `rfd` save and folder pickers do
not exist here. The phone now has a path that keeps the desktop's safety rule without pretending to have a
picker. `apps/sortlens-mobile/src/backup.rs` writes through `Engine::export_backup` into a stamped
`…-sortlens-library.backup` under the Documents folder on iOS (the Files-visible one) and `data_dir/Backups`
elsewhere, never replacing an earlier backup; `latest` orders the folder's `.backup` files, and `restore` calls
`Engine::import_backup` into a fresh `Restored <stamp>` folder beside the archive. The open catalog is never
written, no second archive format is introduced, and the checksum check still runs before any byte is
unpacked. `crates/ui/src/shell.rs` adds the phone-only `Backup` page (`UiState::phone_backup`,
`phone_backup_page`) with the two existing Settings rows, the pixels-not-copied note and the separate-folder
rule; the host opens it from `Action::Backup` and does the work for `BackupNow`/`RestoreBackupNow`. The
desktop's arms accept the two new actions but still open their own dialogs. Tests (fail-then-pass):
`a_backup_is_a_new_file_each_time_in_the_phones_folder` (failed against the stub with `first backup: "not
implemented"`; now two files exist, the first is unchanged, and `latest` is the second) and
`a_restore_unpacks_beside_the_library_and_leaves_the_open_catalog_alone` (failed with `backup: "not
implemented"`; now the open library keeps the after-backup 1-star change, the restored folder reopens at the
backup's 4 stars, and a second restore gets its own folder). The phone's routed-key audit and all six
catalogues carry the three host sentences and the page's two notes. Files: `apps/sortlens-mobile/src/backup.rs`,
`apps/sortlens-mobile/src/lib.rs`, `apps/sortlens-mobile/Cargo.toml`, `crates/ui/src/shell.rs`, the six
`crates/ui/src/i18n/*.tsv` files, this doc and `docs/ROADMAP.md` (SL-J10). Gates: `cargo test -p sortlens-mobile
--lib` (109), `cargo test -p sortlens-ui --lib i18n` (6), `cargo clippy -p sortlens-mobile -p sortlens-ui
--all-targets -- -D warnings`, and `cargo xtask ci` (exit 0). Not run: `cargo xtask mobile` (this slice changes
no host bridge), `cargo xtask screenshots` (no painted desktop change) and the on-device pass (it needs the
owner, an unlocked phone and the signing identity). Next: M10's repeatable signing and device-testing pass and
release packaging, then the independently observed on-device acceptance; the phone restore path itself is now
implemented and tested on the host, but a real iPhone's Files/Documents round trip remains unproven.

**Progress (2026-12-02, M10's release packaging: the iOS bundle ships as an unsigned IPA-shaped zip).** The
device run used to end at a loose `Sortlens.app`, and a rebuild wrote a new executable under an earlier owner
pass's `_CodeSignature`, `embedded.mobileprovision` and `SC_Info` — signatures over bytes that no longer
existed. `xtask/src/ios.rs` now clears those leaves in place at the top of `build` (`clear_stale_signing`,
tested by `a_rebuild_drops_the_previous_signature_and_profile`), leaves a normal file beside them alone, and
refuses to pack if one cannot go. The same file packs the built bundle into
`target/ios/device/sortlens-<version>-ios-unsigned.ipa`: a stored-member zip whose first member below
`Payload` is `Payload/Sortlens.app/Info.plist`, with directories as their own entries, names relative to the
package, no symbolic link followed, and the archive written to a temporary and renamed, so an interrupted pack
leaves no half archive under the name. `package_file_name` keeps the version and one sanitised label;
`device_summary` names the one app and, in the app's own words, that the package is not an installable IPA —
signing needs an Apple identity and a provisioning profile, which this run did not have (no certificate,
account or device used). `.github/workflows/release.yml` adds the `ios` job (macOS, `aarch64-apple-ios`,
`cargo xtask ios device`); `publish` now needs it, hashes `*.ipa` and attaches `dist/*.ipa`, with one glob per
line. Tests (fail-then-pass): `the_device_bundle_packs_into_a_zip_with_its_signature_inside` (failed when the
test read the central directory from byte zero; it now walks the local headers and checks the end record),
`a_rebuild_drops_the_previous_signature_and_profile`, `the_package_checksums_are_the_ones_zip_readers_verify`,
`an_interrupted_pack_never_leaves_half_an_archive_under_its_name` and
`the_release_workflow_packs_and_attaches_the_ios_bundle` (failed against the workflow before the `ios` job)
and `a_bundle_without_its_info_plist_is_not_packed` (failed before the guard, with an archive written).
The volume's `._` companions and Finder's `.DS_Store` are skipped because a release package carries app bytes,
not folder notes. A real `cargo xtask ios device` run then left `sortlens-0.2.0-ios-unsigned.ipa` holding
`Payload`, `Payload/Sortlens.app`, `Info.plist` and the executable, and `unzip -t` found no errors.
Files: `xtask/src/ios.rs`, `xtask/src/main.rs`, `.github/workflows/release.yml`, `docs/RELEASE.md`, this doc and
`docs/ROADMAP.md` (SL-J10). Gates: `cargo test -p xtask` (84), `cargo clippy -p xtask --all-targets -- -D
warnings`, `cargo fmt --all -- --check` and `cargo xtask ci` (exit 0). Not run: the on-device pass (both physical
devices are `unavailable`; it needs the owner, an unlocked phone and the signing identity), `cargo xtask deny`
(the known AppleDouble advisory-cache parse failure on this machine) and `cargo xtask screenshots` (the known
font-gap baseline; this slice paints nothing). Next: M10's independently observed on-device acceptance, which
remains blocked on a phone this machine can see.

**Progress (2026-12-02, M10's phone pull-to-refresh: a Library grid pulled down at its top re-reads the library).**
The handoff's `PhotoGrid` is wrapped in a `RefreshControl` whose `onRefresh` re-reads the page (`(tabs)/index.tsx`),
and the phone's parity list still called that missing beside `More`'s `Load more photos`. `crates/ui/src/shell.rs`
now owns the gesture: `phone_pull: Option<(Pos2, bool)>` in `UiState` holds the point a finger went down on and
whether it has travelled far enough that lifting reloads. `phone_pull_update` arms only in phone Library, not in
the search results, when the press lands inside the grid viewport, the grid's own offset (written by this frame's
paint) is within half a point of its top, and no range paint, scrub or pinch owns the pointer. The hint comes up
from `PHONE_PULL_HINT` (8 pt) as one 132x28 capsule at the top of the grid saying `Pull to reload`, turns into
`Release to reload` at the vertical `PHONE_PULL_RELOAD` (64 pt, only while the travel is more vertical than it is
horizontal), and is named as a polite live region through `a11y::label_widget`/`a11y::announce`, so a screen
reader hears the same sentence a thumb reads. The lift pushes `Action::ReloadPhotoLibrary` exactly once; the pull
is dropped the moment a drag, a scrub, a pinch or a moved grid takes the pointer, so a grid scrolled away from its
top is scrolling rather than refreshing. The read happens after `phone_drag_update` and after the layout, and a
post-drag filter drops a pull whose grid a drag has just taken off its top: the offset judged is the one the grid
paints on this frame, not the previous one. Two English rows, `Pull to reload` and `Release to reload`, are added
to the six `crates/ui/src/i18n/*.tsv` catalogues.

The gesture was doing nothing on a Files-only phone, and that is fixed here too. `reload_photo_library` in
`apps/sortlens-mobile/src/lib.rs` used to early-return whenever PhotoKit could not read, before it looked at the
app's own folders - which are readable on every phone. It now keeps the `self.importing` guard first (a page in
flight holds the library's next list), rescans the app's own folders through the module-level `rescan_roots`
(the folder watch's `changed` over `places::photo_roots()`, so one pull is one scan of each folder that changed),
and only then takes the iOS PhotoKit branch (`import_cursor = None`, `photos_page::clear`,
`import_photo_library`, and `reloading` only when a page actually started).

Tests (fail-then-pass): `the_phones_grid_reloads_the_library_when_pulled_down_at_the_top` (a 30 pt pull shows
`Pull to reload` and asks for nothing; 120 pt shows `Release to reload` and the lift pushes one
`Action::ReloadPhotoLibrary`; the capsule is gone on the next frame and a second pull does not reload twice;
after a wheel scrolled the grid away from its top and settled, the same 120 pt pull at the top of the viewport
pushes no action) and `a_range_drag_at_the_top_does_not_reload_the_library` (a held-finger range paint started
on `IMG_0001.jpg` and dragged down through `IMG_0002.jpg` reloads nothing and paints no hint). Both were confirmed
load-bearing by mutation: forcing `at_top` true fails the scrolled case with `a pull below the top is a scroll:
[ReloadPhotoLibrary]`, and removing the post-drag filter fails it too. The host's own test,
`a_reload_without_photo_access_still_scans_the_apps_own_folders` in `apps/sortlens-mobile`, walks a folder watch
through untouched -> one copied photo -> the pull that consumed it, and failed against the old early return. The
phone's scrubber test also had to stop stepping the clock backwards once its settle frames became relative
offsets. Files: `crates/ui/src/shell.rs`, the six `crates/ui/src/i18n/*.tsv` files,
`apps/sortlens-mobile/src/lib.rs`, this doc and `docs/ROADMAP.md` (SL-J10). Gates: `cargo test -p sortlens-ui --lib`
(391), `cargo test -p sortlens-mobile --lib` (110), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all
-- --check` and `cargo xtask ci` (exit 0). Not run: `cargo xtask mobile` (no host bridge changed),
`cargo xtask screenshots` (no desktop paint changed) and the on-device pass (it needs the owner, an unlocked
phone and the signing identity). Next: M10's independently observed on-device acceptance, which remains blocked
on a phone this machine can see.


**Progress (2026-12-03, M2's Share: the viewer's frame and the run go to the system's own sheet).** Decision 6's
viewer overflow painted `Info` and `Export…` where the handoff's `viewer.tsx` (1308, 1341) shares `currentId` from
its ellipsis, and `photoSelectionMenu.ts` leads album mode with `Share`; this slice lands both rows. The file
handed over is the library's own, not the downloaded JPEG preview `ios-app/src/utils/shareImage.ts` shares through
expo, because this build's viewer reads the catalog on the device. `crates/ui/src/shell.rs` gains
`Action::SharePhotos(Vec<PhotoId>)`; the viewer's overflow is now three rows (`Share`, `Info`, `Export…`) in a card
tall enough to hold them, and the selection page gained `Share` above `Add to Collection`, pushing the ticked run
and closing the page while keeping the run and the mode. `apps/sortlens-mobile/src/share.rs` (new): `prepare`
resolves each id through `Engine::path_of`, keeps the ones whose file is on disk in the run's order and counts the
rest; `share` asks one sheet for the whole run, refuses with `Nothing to share: the chosen photos have no readable
files` when nothing is readable, and passes a sheet's own refusal through as the run's answer. `sheet` calls the
host's `sortlens_mobile_share_files` with a NUL-terminated pointer array and a count;
`apps/sortlens-mobile/ios/main.m` answers by building one `NSURL` per file and presenting a
`UIActivityViewController` from the topmost controller of the foreground's key window, anchored at the picture's
lower edge because an iPad's popover traps without one, returning 0 presented, 1 no window or no file and 2 off the
main thread. Every host but the iOS app answers `Sharing is not available on this phone`, and the desktop app treats
the action as the phone's, saying `Sharing is the phone app's; the desktop exports copies` rather than growing a
sheet it does not have. The phone's `share_photos` toasts what the sheet answered — `Shared {n} photo(s)` or
`Shared {n} photo(s); {missing} had no readable file`, naming the frames whose files were gone instead of claiming
they shared. Six rows joined all six catalogues: `Share`, both refusals, both counts and the desktop's notice, and
the host's routed-key sweep now reads `share.rs` where those sentences live. Tests (fail-then-pass): the shell's
`the_phones_viewer_shares_the_frame_it_has_open` (open a frame, More, Share) and
`the_phones_selection_overflow_shares_its_run` (tick two, More, Share) failed with the rows disabled (`the overflow
names Share: [...]`, `the run's page leads with Share: [...]`), and the host's
`one_sheet_carries_the_runs_readable_files_in_its_order`, `a_run_with_no_readable_file_asks_for_no_sheet`,
`a_refusal_from_the_sheet_is_the_runs_answer` and `the_share_sheet_is_absent_on_a_host_without_one` cover the run's
order, the missing file, the empty run and the host with no sheet. Still absent, and still honestly: `Delete` waits
on the cull receipt path and the remote viewer's Share on a remote-file fetch. Files: `crates/ui/src/shell.rs`,
`apps/sortlens-mobile/src/share.rs`, `apps/sortlens-mobile/src/lib.rs`, `apps/sortlens-mobile/ios/main.m`,
`apps/sortlens/src/main.rs`, the six `crates/ui/src/i18n/*.tsv` files, this doc and `docs/ROADMAP.md` (SL-J10).
Gates: `cargo test -p sortlens-ui --lib` (393), `cargo test -p sortlens-mobile --lib` (114), `cargo test -p xtask`
(84), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo xtask docs`,
`cargo xtask ios device` (compiled the bridge, linked `Payload/Sortlens.app` and packed the unsigned IPA) and
`cargo xtask ci` (exit 0). Not run: `cargo xtask screenshots` (the known `CRAFT_FONTS_DIR` font-gap baseline),
`cargo xtask deny` (the known AppleDouble advisory-cache parse) and the on-device pass (both physical phones report
`unavailable`, and there is no signing identity). Next: the independently observed on-device acceptance, still
blocked on a phone this machine can see.

**Progress (2026-12-03, M2's Delete: the run's page asks, and its answer runs the cull batch's executor).** The
row decision 6's (7) left absent lands. `photoSelectionMenu.ts` leads album mode with `Share` and lists `Delete`,
but the selection page painted no `Delete` because a click that removes photographs had to ask first and leave a
record. `PhoneSelectionPage` in `crates/ui/src/shell.rs` gains `Delete`: the run's ellipsis now carries `Delete`
above `Cancel` in both scopes, and its page names the count (`{n} photo(s)`), the two modes (`Move to the Trash`,
`Tag only, move nothing`) and the changed-on-disk warning before its one `Delete` answer calls
`Engine::delete_photos(&ids, state.delete_mode.mode())` — the same executor a cull batch uses, so the audit, the
`Flag::Reject` on every applied frame and the `DeletedBatch` the receipt's `Restore` reads are one path, not a
second delete. `Cancel`, Escape and the host's back return to the run's actions with the whole run and every file
still there; a refused batch (a file whose bytes moved since it was indexed) says why, keeps the run and returns
to the actions, nothing claimed to have moved. The receipt opens on its own frame after the answer, and the
selection and the mode leave together — the rejects bin's `Restore` then takes the frames back. No new catalogue
rows: the desktop's Delete dialog already supplied all six. Files: `crates/ui/src/shell.rs`, this doc and
`docs/ROADMAP.md` (SL-J10). Tests (fail-then-pass):
`the_phones_selection_overflow_deletes_the_run_through_its_own_question` failed first at `the run's page offers
Delete: ["Cancel", "Add to Collection", "Share", "Favorite", "Close", "2 selected"]`; with the row landed it then
failed because the answer click took the mode radio and left nothing deleted (receipt absent), proving the
question's modes and its answer are separate steps. The test now ticks two frames, opens the page, proves the
count, both modes, the warning and `Cancel` with the files on disk, picks `Tag only, move nothing`, answers
`Delete`, and reads the receipt (`Batch applied`), the closed page, the empty run, both files still on disk and
both frames at `Flag::Reject`. Gates: `cargo test -p sortlens-ui --lib` (394), `cargo test -p sortlens-mobile
--lib` (114), `cargo test -p xtask` (84), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all --
--check`, `cargo xtask docs` and `cargo xtask ci` (exit 0). Not run: `cargo xtask screenshots` (the known
`CRAFT_FONTS_DIR` font-gap baseline), `cargo xtask deny` (the known AppleDouble advisory-cache parse) and the
on-device pass (both physical phones report `unavailable`, and there is no signing identity). Next: the
independently observed on-device acceptance, still blocked on a phone this machine can see.

**Progress (2026-12-03, the iOS release-workflow test reads a Windows checkout: the windows CI red).**
`ci (windows-latest)` failed before this tick (run 47133094333 on `1552ed9`) at
`ios::tests::the_release_workflow_packs_and_attaches_the_ios_bundle` with `the release workflow has an iOS
job`: the test took the `include_str!` bytes of the workflow and searched for its LF job headers (`ios:`
and `publish:` as one-space lines after a newline), while a Windows checkout hands the same tracked file
back with CRLF, so the job was present and the search could not see it. That is a defect in the test's
reader, not in `.github/workflows/release.yml` (whose one-space `jobs:` are valid YAML and unchanged).
`xtask/src/ios.rs` now reads the workflow through `release_workflow_jobs`, which settles CRLF to LF once and
then returns the iOS and publish job slices; both tests read the same two jobs from either checkout. Red
first: `the_release_workflow_reads_with_windows_line_endings` panicked on the unnormalised reader at
`xtask/src/ios.rs:1499` with `the release workflow has an iOS job`, and passes now;
`the_release_workflow_packs_and_attaches_the_ios_bundle` still reads the shipped rules. Gates this tick:
`cargo test -p xtask` (85), `cargo clippy -p xtask --all-targets -- -D warnings`, `cargo fmt --all --
--check` and the full `cargo xtask ci` (exit 0). Not verified: the Windows runner itself (only the CRLF
text is reproduced here); the `deny` job is still red on the yanked `pin-project-lite 0.2.18` in
`Cargo.lock` (a lockfile bump, not this test), and the `screenshots` run on `636aab3` (47142780792) was
still in progress when this tick ended. Files: `xtask/src/ios.rs`, this doc, `docs/ROADMAP.md` and
`CHECKPOINT.md`. Next: the `deny` job's yanked lock entry, then the simulator interaction pass the
previous tick named.

**Progress (2026-12-03, the yanked `pin-project-lite` entry is bumped and deny reads green).** `deny`
failed on `main` (run 47142780792, job 144382522549) with `error[yanked]: detected yanked crate (try cargo
update -p pin-project-lite)`: `Cargo.lock` held `pin-project-lite 0.2.18`, which crates.io now reports
yanked, while `0.2.19` is the current stable and not yanked. `cargo update -p pin-project-lite` moved that
one entry and its checksum; no manifest constraint changed and no other dependency moved. This repo's first
local `cargo xtask deny` had answered `advisories ok` against a stale index, so the red was reproduced
from the refreshed index rather than claimed from the CI log: with the committed lock restored, the gate
printed `error[yanked]` and `advisories FAILED`, and the bumped lock answers `advisories ok, bans ok,
licenses ok, sources ok` (exit 0). Fail-then-pass without a new test, because the yanked flag is registry
state the lockfile reads, not this repo's code. `cargo xtask ci` exits 0 across the workspace. Not
verified: the pushed run's own `deny` job — this push is its witness. Both physical iPhones still report
`unavailable`; Xcode 27.2 and a booted iPhone 17 simulator are present, so the simulator interaction pass
is the next slice. Files: `Cargo.lock`, this doc, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates:
`cargo xtask deny` (exit 0) and `cargo xtask ci` (exit 0: fmt, clippy, workspace tests, layers, roots,
assets, fonts, version, attribution, a11y, docs, templates and workflows). Next: the simulator interaction
pass on the booted iPhone 17 simulator.
**Progress (2026-12-03, M5's memory grid carries the reference's pushed-route back to For You).** The
finding is read from the handoff, not inferred: `grid.tsx` reads `back_title` from its route params
(70, 94) and, when the screen that pushed it named itself, paints a `GlassPill` holding a
`chevron-back` and that name, labelled `Back to <name>`, whose press calls `router.back()`
(733–742); with no name it paints a bare chevron circle instead (747). `(tabs)/for-you.tsx` hands
`back_title: 'For You'` from its tag album (267) and people (255) pushes, but the memory card's push
(397–413) sends `title`, `session`, `id` and `count` only, so a memory's grid keeps the plain chevron
and a person or keyword album keeps the named pill. The phone's memory grid had neither: the bar's
`Library` and the header's `All Photos` both go to the whole library, so leaving a memory for For You
meant reopening the feed from scratch. `canvas` (in `crates/ui/src/shell.rs`) now reads
`memory_in_effect()` before its header row and paints a `‹ For You` back button above the title while a
memory is in effect, with the accessible name `Back to For You`; it puts `phone_memory` away and lands
on `View::ForYou` on the next frame, so the feed is the screen the person left. The pill is painted
even though the reference's memory push names no `back_title`, because the phone has no navigation
stack to pop: the named pill is the reference's own control for "the screen behind this one", and the
bar's sources stay up here rather than being replaced by it. The first cut painted the pill inside the
title row; on a 402-point canvas it took the room the memory's count is measured against, so the count
stepped aside (`HEADER_COUNT_GAP`) and the existing `2 photos` assertion failed — the pill moved to its
own line for that reason, and the test is what found it. `crates/ui/src/icons.rs` gains `Icon::ChevronLeft`
(`ALL` is 43 now) over the new `assets/icons/chevron-left.svg`, a left-facing chevron at the catalog's
24-unit, two-stroke, `currentColor` shape; every locale has the row `Back to For You` (ar, ja, ko, th,
vi, zh-TW) so a screen reader in any offered language is not read English. Red first:
`the_phones_for_you_feed_opens_an_album_and_a_memory` failed with `Back to For You is in the tree:` and
the frame's spoken labels (the memory grid had no back control at all), then on the dropped `2 photos`
when the pill shared the title line, and passes now walking feed → card → grid → back → feed → card →
grid → back with the memory put away and the whole library behind the feed. Files: `crates/ui/src/shell.rs`,
`crates/ui/src/icons.rs`, `assets/icons/chevron-left.svg` and the six catalogues. Still open from the
reference: the overflow menu beside the play control (`grid.tsx:781–800`) and the album hero's
compressed-name/small-count header the chrome title block becomes on scroll (`AlbumHero` +
`chromeTitleStyle`); the play control itself landed in the entry above. Known deviations kept:
`{n} photos` rather than the reference's `N Items`, and the pill is always the named `For You` form rather
than the reference's plain chevron for pretitled pushes.

**Progress (2026-12-03, M0/M5's For You memory opens its grid, not one photograph).** The finding is
from this tick's simulator pass and from `(tabs)/for-you.tsx`: a memory card there starts a viewer
session over its `image_ids` and pushes `/grid` with the memory's `ids`, its title and its count
(397–413), and `grid.tsx` takes the `idList` path — `useBrowse` disabled, no refresh, no load more
(93–177, 295–299, 699–706). The phone opened the card's cover in `View::Detail` instead, which is a
different invitation: one photograph cannot answer "what did I take that day". `UiState.phone_memory`
now holds the card's `PhoneMemory { title, ids }`; `filter()` asks only for those ids, the canvas
header wears the memory's name over the shell's own count line, pull-to-refresh stands down (the set is
fixed, not a browse), and every other way into the library puts the memory away — the bar through
`open_phone_tab`, `activate_view`, `apply_source`, the `All Photos` chip, and the Albums page's folder,
collection and keyword rows. The memory is in effect only while nothing else narrows the grid, so a
keyword chip or a typed search appearing over it wins, and `More` no longer offers `Load more photos`
over one, because `idList` disables `onEndReached` (93–177, 699–706). The test `the_phones_for_you_feed_opens_an_album
_and_a_memory` seeds two photographs captured over a year ago and untagged-review, presses the `Never
looked at` card, and reads the memory's whole set, its title, its two-photograph count, a pull that
raises nothing, the viewer opened from a cell and `Back to the grid` returning to the memory; then the
album half — a wheel down the feed, the `Beach` card and its keyword scope — stays as it was. Before
the change the card opened `View::Detail` and the test failed on that first assertion. Decision
recorded: the grid counts `2 photos` in the interface language rather than the reference's `2 Items`,
and the way out is the bar or `All Photos` rather than the reference's pushed-route back button, which
the newest entry above supplies for a memory. Simulator: `cargo xtask mobile ios` installed the build on the booted iPhone 17 and
`maestro test scripts/maestro/phone-viewer.yaml` walked the viewer to green — `Library`, `final-drop.jpg`,
`Back to the grid`, `1 of 6`, a tap that hides the strips, a second that brings them back, `More` →
`Info` → `Close`, and `Back to the grid` to `Library` — with each step COMPLETED and its frames in
`/tmp/sortlens-sim/viewer-run/screenshots`; the flow caught its own race, because the viewer hides its
strips after three seconds and the first draft asserted on them after that timer. The For You path
itself was not walked on the simulator, because the six installed fixtures raise no memory: that card is
covered by the shell test, not by a device pass. Gates: `cargo test -p sortlens-ui --lib` (395 passed),
`cargo xtask ci` (exit 0: fmt, workspace clippy, workspace tests, layers, roots, assets, fonts, version,
attribution, a11y, docs, templates and workflows) and `cargo xtask deny` (exit 0, the lock is untouched); not
run: `cargo xtask mobile android` (this Mac's NDK still lacks `aarch64-linux-android-clang`) and `cargo xtask
screenshots` (the known `⌘K` font-gap failure on this Mac, and the walk above is the simulator witness).
Files: `crates/ui/src/shell.rs`, `scripts/maestro/phone-viewer.yaml`, this doc and `docs/ROADMAP.md`.

**Progress (2026-12-03, M5's phone Collections header makes a set: `+ New Collection…` asks for the name in the page).** The finding is read from the handoff, not inferred: `(tabs)/albums.tsx` (267–290) puts `+ New Collection` in the Collections section, asks for the name with `Alert.prompt` under the sentence "Collections group photos that are already in your library." and `Cancel`/`Create` answers, and only then calls `api.createCollection` and opens `/grid` on the new `collection_id`. The phone's page had the list but no way to add to it, and the desktop's `+ New collection` row (`crates/ui/src/shell.rs`, `collection.new`) makes a default name and starts an inline rename, which on a phone would be a second page painted over the field. `albums_page_body` now paints, between the `Collections` heading and its rows, either the form or the row: the row `+ New Collection…` (`Icon::FolderPlus`) holds the form's place, so the field arrives under the thumb that lifted it and the page behind it does not move, and `UiState.phone_new_collection` holds the name while it is up. `new_collection_body` is the navigation row's field-plus-answers idiom: a full-width `TextEdit` hinted `Name` that takes the caret every frame, the handoff's sentence beneath it as a hint, and `Create`/`Cancel` buttons reachable by name in the accesskit tree; Enter is `Create`. `Create` hands `AlbumChoice::CreateCollection(name)` to the page's own dispatch after it has painted, which calls `Engine::create_collection` — the same engine call the desktop row makes — and on success stands every other scope down (`phone_memory`, root, folder, keyword, both searches), sets `collection_filter` with `Sort::Natural`, lands on `View::Library`, says `Created {name}` and closes the page; an empty name is the engine's own refusal `a collection needs a name`, announced as a problem and leaving the form up, where the handoff's alert also keeps its prompt. `Cancel` and Escape put the form away and leave the list where the person was standing (`dismiss_top_window` closes the form before the page), and any road off the page — a folder row, `Close`, a back gesture, a widening window — drops the form. `AlbumScope` became `AlbumChoice` because the page now carries answers as well as scopes. Both rows are in all six catalogues (`New Collection…`, `Collections group photos that are already in your library.`), and the empty-list sentence stays as a hint. Red first: `the_phones_albums_page_asks_for_a_name_and_creates_a_collection` failed on the creating frame still painting the page it was given (the grid is the next frame, so `Nothing matches these filters` was absent from a tree holding `Create`, `Cancel` and the handoff's sentence), then on the list row reading `Trips, 0` rather than `Trips, 0 photos`; it now walks row → form → empty `Create` refused → typed name → Enter → `Trips` created and open as an empty grid → the row listed → `Cancel` → Escape → Escape. Files: `crates/ui/src/shell.rs` and the six catalogues. Still M5's: the handoff's `New Album`, `Upload` and `Auto-upload` rows (server-only, after M8), the server's album and collection semantics, and the remaining M5 screens.



**Progress (2026-12-03, the phone's Albums page heads the handoff's People & Places section).** The audit is
`ios-app/app/(tabs)/albums.tsx` (543–557), not a screenshot: the handoff puts a `People & Places` heading
between its collections and its media types, with two rows under it — `People` (`people` glyph, "Review face
groups and add names", tint `#AF52DE`, pushing `/people`) and `Places` (`map` glyph, "Photos with GPS", tint
`#FF9500`, pushing `/places` with no browse params). The phone's Albums page had Folders, Collections, Media
Types, Tools and Keywords and no such section, so the whole library's map the handoff reaches from Albums could
only be reached through `More` here. `crates/ui/src/shell.rs` gains `AlbumChoice::Places`; `albums_page_body`
paints the section after Collections with the `Places` row (`Icon::Pin`), whose press closes the page and calls
`activate_view(state, engine, View::Places)` — the road `More`'s row and the memory grid's take — so the page it
opens is the whole library's map over the shipped land, with its own sentences, pins and `Show all places`, not
an album's. The row carries the library's own located count (`Engine::geotagged`) where the handoff's carries a
descriptive subtitle, the same trade the Media Types rows make, because the phone's list row has one accessory
and the count is the question the row answers. `People & Places` has a row in all six catalogues and no other
literal is new. The section's `People` row is withheld, not faked: face groups are the handoff's server data and
this engine has none (M8 work), the same way the album menu withholds `Upload` and `Auto-upload`; a row that
opens nothing would promise a screen the phone does not have. Red first: `the_phones_albums_page_opens_the_places_it_holds`
failed with `the page heads the handoff's section: ["No keywords yet.", "0", "Keywords", "Rejects", … "Media
Types", …]` while the section was withheld, and now walks Albums → `People & Places` → `Places, 3` → the whole
library's `Map of 3 photo(s) with a location, in 2 pin(s)…`, `Brighton, 2 photos` and `33.87S 151.21E, 1 photo`
→ Escape → the grid naming all four photographs, with no `People` row in the tree. A Maestro flow
(`scripts/maestro/phone-albums-places.yaml`) walks the same road on the booted iPhone 17 simulator. Known
deviations: the section's heading carries one row where the handoff's carries two, and the map's back closes to
the grid rather than to the Albums page it was pushed from (the Places page has no pushed-route pill; the memory
grid's `‹ For You` is the precedent for one). Open: the handoff's `People` row and its people page wait on M8's
face groups, and the Albums header's create/upload/auto-upload menu is the server client's. Files:
`crates/ui/src/shell.rs`, the six `crates/ui/src/i18n/*.tsv` catalogues, `scripts/maestro/phone-albums-places.yaml`,
this doc and `docs/ROADMAP.md`.

**Progress (2026-12-03, M5's album menu heads its rows with the album's own cover).** The finding is read from the handoff, not inferred: `ios-app/src/components/AlbumOverflowMenu.tsx` opens its `GlassActionMenu` with a `header` block (`styles.header`: 14/10 padding, gap 12) holding a 44-point `AuthImage` whose `coverImageId` the caller passes — the scope's own cover, with a `thumbFallback` plate when it has none — beside the album's name and its count (`styles.thumb`: 44×44, `borderRadius` 10). The phone's menu named the scope and counted it but painted no cover: the page's shared `dialog_page` header is one 52-point title line and the body's first row was the count `hint`. `crates/ui/src/shell.rs` gains `phone_album_menu_header`, the menu's own first row: the scope's first frame through `Engine::page`/`state.filter()` and `Thumbnails::sharp_or_blur` at `GRID_SIZE`, painted with `cover_uv` and `cached_tint` in a 44-point square, the `IMG` plate and faint type when no texture is resident, and the count beside it. The cover is an `Image` node named `Cover of {title}` through `crate::a11y::label_widget`, and the count a `Label` of its own words, so a reader hears the frame and the number as one header rather than two anonymous glyphs. `phone_album_menu_page` takes `thumbs` and every caller hands it the grid's own store; both the collection menu and the recycle bin's rows carry the cover, and the hero's `Cover of {title}` row is reused, so no catalogue row is new. Red first: `the_phones_grid_opens_its_album_menu_and_deletes_the_collection`'s new cover assertion failed with `the menu's header carries the album's cover: ["Trips", "2 photos", "Share", "Add photos", "Show Map", "Delete Album"]` and now reads the `Cover of Trips` image beside the count. Known deviations: the handoff paints the cover, name and count in one header band, where the phone keeps the shared page header's 52-point title and paints the cover beside the count in the body's first row, because `dialog_page` is the one header every page shares and the hero's own cover already names the scope; the cover is square where the handoff rounds it 10 points, the same as the album hero's cover above it. Gates: `cargo test -p sortlens-ui --lib` (401 passed), `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo xtask ci` (exit 0), `cargo xtask snapshot` (every published output unchanged), `cargo xtask mobile android` and `cargo xtask mobile ios` (both built, exit 0, `ANDROID_NDK_HOME=~/Library/Android/sdk/ndk/26.3.11579264`) and `maestro test scripts/maestro/phone-album-menu.yaml` walked the installed simulator build from `Library` through `Album actions` to `Cover of Library` and `6 photos`, and `Close` back to the grid (exit 0). Not run: `cargo xtask deny` (the advisory cache recreates AppleDouble `._RUSTSEC-…` files on the external volume, so `cargo deny` fails to parse the database: `invalid utf-8 sequence of 1 bytes from index 37`), `cargo xtask screenshots` (the known `CRAFT_FONTS_DIR` font-gap baseline; this slice paints on the phone only) and the on-device pass (both physical iPhones report `unavailable`, so the row is read in the tree the host consumes). Files: `crates/ui/src/shell.rs`, this doc and `docs/ROADMAP.md`. Next: M10's independently observed on-device acceptance when a phone is available; until then the phone-side restore path for a verified library backup.

## Library sources (SL-J11)

**Status:** closed 2026-12-07: every phase of this loop is built and ticked, `SL-J11.6`–`SL-J11.9`
through `SL-J11.8`'s Android Keystore bridge, whose one outstanding proof is the on-device walk
this machine cannot run. Phases 0 (audit and design record) and 1 (docs-first reconciliation) landed
2026-12-04, phase 2's model, settings and host manager are done — the shell opens the catalog the
active source names at launch, and a swap opens the target before adopting it without writing the
catalog it leaves — and phase 3 is complete (2026-12-07): first run asks where the photos are,
Settings and the chip switch, and the connect flow pairs; its last named item, the question's own
frame in both committed sets, landed. Phase 4's read path landed
2026-12-05: a launch or a switch fills `Server/Library` from the paired snapshot, the copy is dated by
its own file, the computer's cells and the viewer read the wire and are kept in `Server/Cache/thumbs`
within a byte budget, the launch after that reads the kept files back instead of asking again, and a
tier above the route's own edge is asked and filed at the edge. The whole shell therefore reads either
library today, and the writes (rate, flag, label, tag, collection, staged cull) landed in phase 5. Phase 6's
code has landed 2026-12-06: the row a page paints carries the computer's content key, a send asks
`library.keys` once before its first byte and skips — never removes — the files the computer already
holds, and the grid badges those cells `On server`. The badge's offline answer is the last mirror: at
launch, after a sync and on a switch back to this phone, the copy's keys badge this phone's cells with
the computer away and no run in this session. The Wi-Fi-only choice and per-item progress landed
2026-12-06: `Client::upload_with_progress` reports the desktop's acknowledged bytes for the file in
flight, `SendReport` carries them, and the send section paints the photograph's byte measure under its
place in the queue while a metered link holds the send until Wi-Fi. The first ask reconnects too: a
launch whose snapshot read is refused asks again at a growing wait (five seconds doubling to a minute,
reset by a read that lands), so the computer coming back fills the mirror without a switch. Since
2026-12-06 a plain link is refused off this machine: without a pinned fingerprint only a loopback
address may be spoken to, and every route — pairing, the connection test, a page, a picture, a write,
a send — passes that one door. A phone can revoke its own pairing on the desktop (2026-12-06):
`POST /revoke` removes exactly the bearer's token, and the Send section's `Revoke on the desktop`
forgets the pair here only after the desktop says the row is gone. `Both` means both configured,
one active at a time (product decision 2 above: never silently merge identities). Since 2026-12-06 the
computer's run can also come home: `Copy to this phone` on its selection page reads each row's own
bytes over `/original` into `From computer` beside this phone's library, dedupes on the content key,
and reads the folder into the phone's catalog. Since 2026-12-06 a run can also move off the computer:
`Move to this phone` asks first, names the computer's Trash, and removes exactly the rows this phone
verified — only after its catalog read them.

The in-repo contract is [`docs/scheduled_prompts/sortlens-sources-loop.md`](scheduled_prompts/sortlens-sources-loop.md);
the `SL-J11.x` rows of [`docs/ROADMAP.md`](ROADMAP.md) are the queue. Each tick ships one bounded slice
of the first open phase, with the failing-then-passing test, its gates and a dated progress note here.

### What the audit found (2026-12-04)

Read, not inferred — these are the pieces a whole-shell source has to move, and what each one is today:

- **`Source` is a filter, not a library.** `crates/ui/src/shell.rs`'s `Source` is `All`/`Added`/`Picks`/
  `Rated`/`Missing`/`Rejects`, the sidebar's photo scope, and every screen already switches on it. The
  SL-J11 type therefore cannot be called `Source`: the contract's `LibrarySource { Phone, Server, Both }`
  and `ActiveSource` go in `apps/sortlens-mobile/src/prefs.rs` beside `PhonePrefs`, whose `Library` is
  today only the grid's sort and column count.
- **One engine, one folder, at launch.** `apps/sortlens-mobile/src/lib.rs` opens exactly one catalog:
  `Engine::open(backup::open_library(&data_dir))`, with the thumbnails, the photo-page cursor and the
  desktop page cache all rooted at the same `data_dir`. The one existing swap is `backup::reopen` (the
  Backup page's rollback rung), which opens the recorded folder *before* adopting it and leaves the
  other folder untouched — that is the `SourceManager` pattern to copy, not a new one to invent.
- **The desktop is already a screen, not a source.** `PhoneTab::Desktop` and `UiState.phone_shelf`
  paint the paired desktop as a page of its own; `RemoteBrowse`/`RemoteRow` carry one paged window of
  rows (`library.page`) and `RemoteView` carries one photograph's preview and annotation writes. The
  grid, Search, Albums, collections, keywords, stats and the cull surface never read any of it. The
  bar offers that screen only while `SendSurface.paired`, so an unpaired phone never shows a door onto
  nothing.
- **The pairing surface exists.** `SendSurface` (host, port, paired, sending, checking, discovering,
  `SendAttempt` backoff, `RemoteBrowse`) is fed by the host every frame; Settings → `Sync & devices`
  paints the desktop address, the pairing code, the test and the discovered rows; `DesktopLink`
  (`apps/sortlens-mobile/src/send.rs`) owns pair/test/discover/read-page and the pinned TLS `Pin`; the
  token lives in the vault (`apps/sortlens-mobile/src/secret.rs`), never in `[desktop]`.
- **The wire is the registry with an allow-list.** `apps/sortlens-server` answers `GET /health`,
  `POST /pair`, `POST /api`, `POST /upload` (+ `GET /upload/<id>`), `GET /thumb/<id>/<n>`; `crates/remote`'s
  `allowlist::TABLE` names the accepted commands, and its `audit()` runs at server start. The read
  scope already reaches `library.page`, `library.stats`, `library.roots`, `library.history`,
  `library.jobs`, `library.health`, `library.changed`, `library.deleted`, `library.audit`,
  `library.snapshot`, `tag.keywords`, `tag.registry`, `collection.search` and `memories.list`; the
  annotate and cull scopes reach the writes the shell already makes. No second API is needed for the
  read path.
- **A mirror has its transport and store today, not its driver.** `Client::snapshot` reads
  `library.snapshot` under the read scope, `DesktopLink::read_snapshot` carries it on the paired wire,
  and `mirror::write` installs it as the catalog the Server source opens; no new endpoint is needed.
  What is missing is the delta: `library.history` reports a `seq` but is a recent-change log, not a
  replayable op stream, and `library.changed` is a disk-health check, not a change feed. **Amended
  2026-12-05:** the trigger and driver landed — a launch and a switch to the computer's source start
  `DesktopLink::read_snapshot`, and `SourceManager::replace_mirror` installs the answer over the open
  mirror by closing it first — so the delta is the wire's only missing half.
- **Dedupe has a cheap key, not a content hash.** `Photo.key` (a scan-time `u64` identity) is in every
  `library.page` row and in the snapshot; the perceptual hash lives only in the engine's similarity-
  pass cache, so phase 6 can dedupe on `key` and would need an engine-side answer for anything finer.
  `RemoteRow` currently drops `key`, so phase 6 adds it to the row it reads.

### Design decision: a mirror catalog, not a UI data provider

The contract's phase 0 asks for the comparison and the winner. **The mirror wins.** `Engine` already
owns filtering, sorting, search, keywords, collections, stats, cull decision and the viewer's page; a
UI-side data-provider trait would have to stand a second implementation under each of those reads and
under every write, and would put the source question in the shell instead of in the host that owns the
catalog. The mirror keeps one shell and one `Engine` API: the Server source opens an `Engine` over a
catalog written from the desktop's snapshot, in its own data directory, and writes go out through the
allow-list and `pending.rs` (held edits, reconciled on `StaleRevision`) exactly as the remote viewer's
do today. Costs, recorded so they are not discovered as defects: a large desktop's snapshot must be
saved and re-read between sessions (bounded by the sync, not by the frame), and the mirror must keep
the desktop's `root`/`rel` for the server facts while never treating them as local files — the mirror
is not a root and must not be scanned, watched or imported from.

### Phases (dependency order; one bounded slice per tick)

- **0 — Audit and design record.** This section and the `SL-J11.x` rows; no behaviour change.
  **Done 2026-12-04.**
- **1 — Docs-first reconciliation.** Amend, each with a dated note: `README.md` (no third-party cloud;
  optionally your own computer), `docs/PLAN.md` non-goals and locked decisions, `docs/MOBILE_PLAN.md`
  decision 2, the security-constraint paragraph and the M3/M8/M9 notes that say the phone has no remote
  library browser, `docs/ARCHITECTURE.md` §10, `docs/UX.md`, `docs/FEATURES.md`, `docs/BEHAVIOUR.md`,
  `docs/CLI.md` if the server gains verbs, `docs/RELEASE.md`, `docs/USER_TESTING.md` and
  `docs/scheduled_prompts/sortlens-continue-loop.md`. Gate: `cargo xtask docs`.
- **2 — Source model and settings.** `LibrarySource { Phone, Server, Both }` and `ActiveSource` in
  `prefs.rs`; migrate an old `[desktop]` token to `Both` and no token to `Phone` without ever resetting
  a pairing; per-source data dirs; a host `SourceManager` that swaps engines without writing the other
  (the `backup::reopen` pattern). **Done 2026-12-04.**
- **3 — Onboarding and switcher.** First run asks where the photos are (This phone / My computer /
  Both, with `Set up later` falling back to Phone); connect flow (discover, confirm fingerprint, code,
  test, done); Settings → Library source; a source chip with connection state. Every string through
  `tl!` with rows in all six catalogues; safe areas; one accessibility element per control; screenshots.
  The desktop layout stays unchanged.
  **Bootstrapped 2026-12-04:** the connect flow lands the last control point: the question's
  `Connect your computer` opens a phone page painting the extracted `pairing_form` Settings already
  uses, and `Done` returns to the question with the computer rows open. The code half of this phase is
  complete; the screenshot half still has no baseline from this Mac (24/30, recorded in the progress
  note below), so the phase is not ticked.
- **4 — Server read path.** Background mirror sync on the phone (snapshot first, a delta when the wire
  has one), lazy byte-budgeted thumbnails and previews, and offline reads from the last mirror with a
  `last synced` label.
  **Bootstrapped 2026-12-04:** the mirror's transport and store land. `DesktopLink::read_snapshot` reads
  `library.snapshot` on the paired wire (one `/api` command, the same token, address and pin as the
  page), and `mirror::write` opens the snapshot in memory before touching disk, writes
  `Server/Library/snapshot.json` through a temporary file and a rename, clears the old log and reopens
  the folder as the catalog the Server source already opens. A mirror whose log holds local operations is
  refused rather than silently replaced, so a sync cannot drop a change the computer has not answered
  for.
  **Done 2026-12-05:** the trigger is a launch, a switch to the computer's source or the refresh
  clock (2026-12-06), and
  `SourceManager::replace_mirror` swaps or writes the mirror without touching the other library; the
  copy is dated by `mirror::synced_at` in epoch seconds and the chip and Settings say `Last synced …`;
  the computer's cells and viewer read the paired wire and are kept in `Server/Cache/thumbs` under
  `Cache::enforce_budget`; a kept tier is decoded back on the next launch (a damaged copy is re-asked);
  and a remote cache is told the route's largest edge, so the viewer's 2000 px ask is the 1024 the wire
  serves, filed under 1024. The delta is not a slice until the wire grows a change feed the server does
  not have; the launch, switch and refresh snapshot is the sync this phase specified. Evidence in the
  progress notes below.
- **5 — Server write path.** Rate, flag, label, tag and collection through the allow-list and
  `pending.rs`, optimistic apply, reconcile on `StaleRevision`; staged cull syncing; the server-side
  delete scope behind its own confirmation, audit entry and undo receipt.
- **6 — Cloud upload.** Dedupe on `key`, resumable upload, per-item progress, Wi-Fi-only, keep-or-remove
  after upload, and `On server` badges.
- **7 — Both-mode extras (owner opt-in).** Copy or move between sources; the optional merged timeline
  with a source badge, identity by content hash.
- **8 — Connectivity hardening.** QR or deep-link pairing payload (host, port, fingerprint, one-time
  code), reconnect and backoff states, revocation UI, a VPN guide, plaintext refusal off loopback, and
  Android Keystore parity or an honest note.
- **9 — Verification and docs sweep.** Full gates, a fresh toolchain and device probe, an honestly
  recorded on-device or simulator walk, the ROADMAP ticked, `README.md` status, a CHECKPOINT entry and
  a search for the stale phrases (`no cloud`, `phone does not yet expose a remote library`).

**Progress (2026-12-04).** Phase 0: the audit above and the design decision are written; the loop's
contract was restored to the repository (`docs/scheduled_prompts/sortlens-sources-loop.md` — it existed
only as an uncommitted file and in a checkpoint, and this doc's section now names it as authoritative).
Files: this section, `docs/ROADMAP.md`'s `SL-J11.x` rows and the contract file. Gates: `cargo xtask ci`,
`cargo xtask docs` and `cargo xtask snapshot` (no scene or string changed; the catalogues are untouched).
Next: phase 1, the docs-first reconciliation, or phase 2 if the docs sweep is claimed by another loop
first.

**Progress (2026-12-04, phase 1's docs-first reconciliation).** The promises this feature changes are amended
where they are read, each with a dated note: `README.md` says "no third-party cloud" and names your own
computer as an optional server; its status paragraph now counts SL-J11 as the second open buildable row.
`docs/PLAN.md`'s non-goal rejects third-party cloud while admitting the owner's own computer, and D8 carries
the three-mode extension. Decision 2 above, the evidence bullet that says the phone has no remote-server
browser, the security paragraph and the M3/M8/M9 notes are amended in place. `docs/ARCHITECTURE.md` §10
gains the planned mirror-catalog bullet and stops calling the optional server a cloud service.
`docs/UX.md` names the three planned source surfaces — the onboarding question, Settings → Library source
and the header chip with its offline state — and the upload screen's additions, all marked planned.
`docs/FEATURES.md` gains the SL-J11 row; `docs/BEHAVIOUR.md` gains the normative remote-source section
(staged remote cull only, `StaleRevision` conflicts refused rather than overwritten, content-identity upload
dedupe, labeled offline reads); `docs/RELEASE.md` names the source choice as missing;
`docs/USER_TESTING.md` gains UT-J11; and `docs/scheduled_prompts/sortlens-continue-loop.md` gained its
boundary with this loop. `docs/CLI.md` needed no change: the server gains no verb in this feature. The gate
grew a check so the sweep cannot come undone: `cargo xtask docs` now requires each of the nine documents the
change touches to name SL-J11 and README to drop the retired "No account, no cloud" sentence. Files:
`xtask/src/main.rs`, those nine documents, this section and `docs/ROADMAP.md`. Gates: `cargo xtask docs`
(red first with the ten problems it named, then `ok`), the full `cargo xtask ci` and `cargo xtask snapshot`
(no scene or string changed; the catalogues are untouched). Next: phase 2, the `LibrarySource` /
`ActiveSource` model and its migration in `prefs.rs`.

**Progress (2026-12-04, phase 2's source model and settings).** A file written before the choice
existed now gains it from the pairing it records, once: an unpaired phone answers `Phone` for both
the configured and the active source, a paired one answers `Both` with `Phone` active (the shell
has never read a desktop catalog, so no upgrade switches one on), and the migration writes no part
of the pairing — address, port and the device name are compared, then left as they were.
`LibrarySource { Phone, Server, Both }` and `ActiveSource { Phone, Server }` live in
`apps/sortlens-mobile/src/prefs.rs` with `id`/`parse` over the ids the document stores (`phone`,
`server`, `both`), so an id from a later build reads as a default instead of a damaged file. A
choice is not a connection: a stored source that reads the desktop answers `Phone` while the file
records no pairing — Settings' Remove and Clear local data both leave that state — and Clear local
data now forgets the choice with the pairing it named. `places::active_library_dir` names the two
catalogs: this phone's library keeps the `Library/` folder it has always had, and the desktop's
mirror gets `Server/Library`, neither inside the other. `prefs::migrate_sources` writes the
inferred choice at launch, before any surface can change it, so a later switch is the person's and
is not inferred away on the next launch. The shell still opens this phone's library: the folder the
choice names is opened by the `SourceManager` this phase still owes and by the mirror in phase 4.
Files: `apps/sortlens-mobile/src/prefs.rs`, `apps/sortlens-mobile/src/places.rs`,
`apps/sortlens-mobile/src/lib.rs`, this section and `docs/ROADMAP.md`. Fail-then-pass: the five new
tests did not compile against the previous build (44 errors — `E0425 cannot find function
migrate_sources`/`active_library_dir`, `E0433 cannot find type LibrarySource`/`ActiveSource`,
`E0599 no method named library_source`/`active_source`/`paired`) and pass now. Gates:
`cargo test -p sortlens-mobile --lib` (128), `cargo clippy -p sortlens-mobile --all-targets -- -D
warnings`, `cargo fmt --all -- --check`, the full `cargo xtask ci` (exit 0) and `cargo xtask
snapshot` (every published output unchanged; no scene or string was touched), plus `cargo xtask
mobile`, which checks both phone targets — the NDK is installed but `ANDROID_NDK_HOME` is not set
in a fresh shell, so the gate answers "failed to find tool aarch64-linux-android-clang" until it
is set, then passes. Not run: `cargo xtask screenshots` (no paint changed) and `cargo xtask deny`
(the known AppleDouble advisory-cache parse failure this machine's previous entries record). Next:
the rest of phase 2 — a host `SourceManager` that opens the active
source's catalog at launch and swaps engines without writing the other (the `backup::reopen`
pattern) — then phase 3's onboarding question and switcher.

**Progress (2026-12-04, main's red CI: a settings switch keeps its identity while a row lands above it).**
No SL-J11 phase advanced this tick: CI on `main` was red at `97d3e6c` (run 47406102416, `ci
(windows-latest)`), and this loop's rule is that fixing it is the slice. The failing test is
`the_updates_settings_section_gates_the_check_behind_consent`, which clicks the consent switch
through the real widget: it passes on this Mac and failed there with "the click reached the
engine". The cause is identity, not coordinates. The settings body is one long `Ui`, and egui
numbers a widget's id after the widgets painted before it; the AI section's model rows arrive from
a worker, so their landing renumbers every control below them. A press before that landing and a
release after it name two different ids, and `interaction::interact` drops the click because the
switch that was pressed no longer exists under that id. On the Windows runner the worker's answer
can land inside the click's press/release gap; on this Mac it lands before the switch is first
painted, which is why the test never failed here. `settings_body` now paints the AI and update
sections in scopes whose ids are fixed to the sections (`UiBuilder::scope_id` with
`egui::Id::unique("sortlens.settings_ai_models")` and `"sortlens.settings_updates"`), not to their
place in the tree; `push_id` would still seed the scope from the parent's widget count and keep
the bug. A control below a row that arrives late — the AI rows, `Check now`, the phone-appearance
row — now keeps its identity, so a click that straddles the landing is kept. Files:
`crates/ui/src/shell.rs` and this section; `docs/ROADMAP.md` needed no change, its SL-J11.2 row
already reads part-landed. Fail-then-pass: `a_settings_switch_keeps_its_identity_when_a_row_lands_above_it`
was red on the same click — with the row added while the button was down the release was dropped
and the switch stayed off ("the release reached the switch it was pressed on") — and is green now.
Gates: `cargo test -p sortlens-ui --lib` (405 passed), `cargo clippy -p sortlens-ui --all-targets
-- -D warnings`, `cargo fmt --check -p sortlens-ui`, the full `cargo xtask ci` (exit 0),
`cargo xtask snapshot` (every golden unchanged) and `cargo xtask mobile ios` (the iOS target
checks). Not run: the Android half of `cargo xtask mobile` — this machine has no NDK
(`aarch64-linux-android-clang` is absent), so CI's runner is the Android check — and
`cargo xtask screenshots` (the known `CRAFT_FONTS_DIR` font-gap baseline; no paint changed). Not
touched: `an_announcing_start_is_heard_with_its_name_and_served_port`
(`apps/sortlens-server/tests/deployment.rs:138`) failed in the run before this one because the
discovery UDP port was in use; it is a different flake, and it did not reproduce here. Next:
unchanged — the rest of phase 2, a host `SourceManager` that opens the active source's catalog at
launch and swaps engines without writing the other, then phase 3's onboarding question and
switcher.

**Progress (2026-12-04, main's red CI: a clock tie between two backups).** No SL-J11 phase
advanced this tick: CI on `main` was red at `bff5cba` (run 47438182370, `ci (windows-latest)`), and
this loop's rule makes fixing it the slice. The failing test is
`backup::tests::a_backup_is_a_new_file_each_time_in_the_phones_folder`: `latest` answered
`{stamp}-sortlens-library.backup` where the second export's `{stamp}-1-sortlens-library.backup` was
expected. The export was not at fault; the ordering was. `latest` sorted a folder newest-first on
`(modification time, file name)`. A folder whose clock is coarser than the tap — the Windows
runner's temp folder dated both archives of one second alike — makes the times compare equal, and
the descending name compare then puts `…-sortlens-library.backup` above
`…-1-sortlens-library.backup`, because `s` sorts after `1`; a restore would open the archive the
second export had already moved past. `latest` now also parses the order its own names record
(`taken_by`: the stamp in seconds, then which of that second's archives it is, the bare name being
zero) and sorts on `(modified, taken_by, name)`, so a tie resolves on the numbers the name carries;
a name the scheme does not know sorts with the oldest rather than spoiling the order. Files:
`apps/sortlens-mobile/src/backup.rs` and this section; `docs/ROADMAP.md` needed no change (no
`SL-J11.x` row moved). Fail-then-pass: `a_filesystem_clock_tie_still_restores_the_later_backup`
gives two archives of one second — the first export and a copy of it under the `-1-` name — the
same modification time and asserts a restore reads the later one; it failed on this Mac with
exactly the Windows runner's left/right and passes now. Gates: `cargo test -p sortlens-mobile --lib`
(129 passed), `cargo clippy -p sortlens-mobile --all-targets -- -D warnings`,
`cargo fmt --all -- --check`, the full `cargo xtask ci` (exit 0) and `cargo xtask snapshot`
(every golden unchanged). `cargo xtask mobile ios` checks the iOS target; the Android half was not
run because this machine has no NDK (`aarch64-linux-android-clang` is absent), so CI's runner is
that check. Not run: `cargo xtask screenshots` (no paint changed). The Windows runner itself has
not re-run this fix; the new test reproduces its ordering on macOS. Next: unchanged — the rest of
phase 2, a host `SourceManager` that opens the active source's catalog at launch and swaps engines
without writing the other, then phase 3's onboarding question and switcher.

**Progress (2026-12-04, phase 2's host manager opens and swaps the chosen catalog).** The phone no
longer opens one fixed folder. `apps/sortlens-mobile/src/sources.rs`'s `SourceManager` owns the
`Engine`, the active source and the folder it lives in. `open` reads the folder the settings name —
the folder a verified restore adopted when one is recorded (`backup::open_library`), or the mirror's
`Server/Library` — and keeps the launch's old answer of an empty engine and the reason when that
folder cannot be read. `switch` opens the target before adopting it, the `backup::reopen` rule: a
folder that cannot be opened answers `Err` with its name and leaves the engine, the active source and
the recorded folder alone, and the catalog being left is never written, so its cursors, culls and
held edits stay. A tap on the source already open opens nothing. The launch's migration of the source
choice now runs before that open, so a file from before the choice existed has its answer on the first
frame. The restore and rollback pages hand the engine they opened to `adopt_phone_library`, which
re-reads the folder from the record `adopt` wrote. Every shell action, scan, backup, share, batch poll,
remote-write removal and clean exit goes through the manager; no screen learns which library it reads.

Two limits are recorded rather than discovered later. The mirror is empty until phase 4 fills it, and
the phone-only actions (scan, backup, restore) still apply to whichever catalog is open, so phase 3's
switcher must gate them while the mirror is the active source — **closed 2026-12-06**: the empty copy
names itself, every import door refuses in one sentence and the Backup page and host refuse the phone-only
actions (the note at the end of this section). The thumbnail cache is still one folder for both catalogs;
it moves apart with the mirror's own thumbnails in phase 4.

Fail-then-pass: the six tests in `sources.rs` did not compile against the previous build (E0432: no
`SourceManager`, no `catalog_dir`) and pass now. They cover the launch on both sources, a launch after
a restore, a switch that fingerprints both folders before and after each direction, a switch to the
open source, a refused open, and the restore's adoption. `cargo test -p sortlens-mobile --lib` is 135.

Gates: `cargo clippy -p sortlens-mobile --all-targets -- -D warnings` (exit 0); `cargo fmt --all --
--check` (exit 0); `cargo test -p sortlens-mobile --lib` (135); `cargo xtask ci` (exit 0, layers, docs,
a11y and workflows included); `cargo xtask snapshot` (exit 0, five golden tests); `cargo xtask mobile
ios` (exit 0). Not run: the Android half of `cargo xtask mobile` (no NDK on this machine) and `cargo
xtask screenshots` (no paint changed). **Main's CI is red independently of this slice:** run
`47447688016` at `b3db239` failed only the `screenshots` job (`settings_sync_paints_in_both_themes`,
both `lavapipe/settings-sync-*` goldens; the job first went red at `bff5cba`), and the run was still in
progress when this tick checked at STEP 1. Under the loop's STEP 1 the next tick repairs that golden
before taking another phase. Next: phase 3's onboarding question, Settings row and source chip, which
now call this manager's `switch`.

**Progress (2026-12-04, main's red CI: the swap's live lock and the stale settings-sync goldens).** Run
`47452034530` at `7b2869a` was red in two jobs; under the loop's STEP 1 the repair is this tick's slice,
and no SL-J11 phase advanced. (1) `ci (windows-latest)` failed
`sources::tests::a_switch_opens_the_other_library_and_leaves_the_one_it_left_unwritten` with a
`library.lock` in the library being left that the before-fingerprint did not have. The cause is the
measurement, not a write: every open library holds `library.lock`, Windows refuses to read a file whose
lock another handle holds, and the swap closes the catalog it leaves — so the helper skipped the lock
while it was open and read an empty file a moment later, and reported the unchanged library as written.
`fingerprint` now leaves `sortlens_catalog::store::LOCK_NAME` out: the lock is the handle, not content,
while `ops.log` and `snapshot.json` stay in, and both directions of the swap (and the tap on the open
source) still compare the catalog's bytes. Fail-then-pass:
`the_live_lock_file_is_not_part_of_what_a_fingerprint_compares` was red with exactly the runner's
left/right (`[("library.lock", []), ("ops.log", …)]` against `[("ops.log", …)]`) and is green;
`cargo test -p sortlens-mobile --lib` is 136. (2) The `screenshots` job failed
`settings_sync_paints_in_both_themes` on both `lavapipe/settings-sync-*` goldens, first at `bff5cba`.
The committed pair predates that commit's section scopes: `ai_models_section` and `updates_section`
now paint in a `Ui` whose own bounds come from the window, so their paragraphs stop wrapping at the
dialog's 360-point default and the auto-sized window at 1700 points is about 60 points wider with its
content reflowed; the scrolling 620-point scene keeps 360 and is unchanged. The pair was refreshed from
run `47452034530`'s own painted frames, which is not a blind adoption: the same scene painted on this
Mac matches those frames to 222 (paper) and 456 (charcoal) changed pixels of 1.53M — antialiasing only —
while the committed pair differed by about 60k, and `settings-short-paper` and `phone-charcoal` still
match their committed baselines to 222 and 233, so the rest of the set is current. Files:
`apps/sortlens-mobile/src/sources.rs`, `crates/ui/tests/snapshots/lavapipe/settings-sync-paper.png`,
`crates/ui/tests/snapshots/lavapipe/settings-sync-charcoal.png`, this section and `CHECKPOINT.md`;
`docs/ROADMAP.md` needed no change. Gates: `cargo fmt --check -p sortlens-mobile`, clippy on the
crate with `--all-targets -- -D warnings`, `cargo test -p sortlens-mobile --lib` (136), the full
`cargo xtask ci` (exit 0), `cargo xtask snapshot` (exit 0, five goldens) and `cargo xtask mobile ios`
(exit 0). Not run: the Android half of `cargo xtask mobile` (no NDK on this machine) and `cargo xtask
screenshots` — a Mac has no lavapipe set, and its renderer differs from the software rasteriser by more
than the harness's zero-failed-pixel tolerance, so the committed frames are the CI renderer's own paint
and the next CI run is that gate's proof. Next: SL-J11 phase 3's onboarding question, Settings row and
source chip, which now call `SourceManager::switch`.

**Progress (2026-12-04, phase 3's Settings → Library source).** The phone's Settings now opens with the
question the whole shell answers from: which catalog it reads. The shell (`crates/ui/src/shell.rs`) gains
`LibraryChoice { Phone, Server, Both }` with the three catalogue words and `opened`, the request
`Action::SetLibrarySource { mode, active }`, and `library_source_section`, painted by the phone's
`settings_page` before `settings_body`'s sections — not in the body the desktop's window shares, so a
desktop never offers a choice it cannot make. Three radios — `This phone`, `My computer`, `Both` — and, in `Both`, a
`Reading this phone`/`Reading my computer` pair, because both keeps one of its two libraries open and the mode
alone does not say which; choosing a mode never moves the person's place on its own. A row that names the
computer is disabled while `SendSurface::paired` is false and the section says `Pair your computer from Send to
desktop first.`; a paired setup that reads the computer gets the copy's note, `The computer's library is a copy on
this phone; it is empty until it has been synced.` The host half: `apps/sortlens-mobile/src/sources.rs`'s
`choose_source` opens the target catalog first and writes `prefs::remember_sources`'s two ids only after it
opened, so a folder this app cannot read leaves the file's mode, the engine in hand and the next launch where
they were; the `SetLibrarySource` arm in `lib.rs` maps the shell's words to the stored ids, applies it, notices
which library is open and repaints (a failure is the existing `The library could not be opened: {error}`
sentence), and `PhonePrefs::apply` seeds `ui.library_source`/`ui.library_active` from `library_source()`/
`active_source()` so the ticked row and the open catalog cannot disagree. Two state changes that could have
left the section lying are repaired with it: a verified restore or a rollback that adopts this phone's own
library re-records the choice (mode `Both` when a pairing exists, else `Phone`, always reading this phone), and
Clear local data, which forgets the pairing, switches a shell that was reading the computer's library back to
this phone's own. The desktop's `apps/sortlens/src/main.rs` answers the new request with a no-op arm: a desktop
reads only the library its window opened, and no desktop surface paints the rows. Red first:
`the_phones_settings_choose_which_library_the_shell_reads` did not compile against the previous tree (`no
variant named SetLibrarySource`, `no field library_source`) and now paints the section, taps `My computer` for
`SetLibrarySource { mode: Server, active: Server }`, taps `Reading my computer` in `Both` for `{ Both, Server }`,
and proves an unpaired phone's `My computer` row emits nothing while the pairing note is up;
`a_library_source_choice_opens_its_catalog_and_is_written_down_only_then` proves the host swap writes both ids
and leaves the pairing alone, and that an unopenable mirror writes nothing. Eight new strings, in all six
catalogues: `Library source`, `My computer`, `Reading this phone`, `Reading my computer`, `Pair your computer
from Send to desktop first.`, the copy note, and the two notices `Reading this phone's library` and `Reading the
computer's library`. Known limits, said rather than promised: the onboarding question, the connect flow and the
source chip are SL-J11.3's remaining surfaces, and the computer's library stays empty until SL-J11.4's mirror
driver fills it — the section's note says exactly that. Files: `crates/ui/src/shell.rs`, `crates/ui/src/lib.rs`,
`crates/ui/src/i18n/{ar,ja,ko,th,vi,zh-TW}.tsv`, `apps/sortlens-mobile/src/{lib,sources,prefs}.rs`,
`apps/sortlens/src/main.rs`, this section and `docs/ROADMAP.md`.
Gates: the full `cargo xtask ci` (exit 0), clippy on `sortlens-ui`, `sortlens-mobile` and `sortlens` with `--all-targets -- -D warnings`,
`cargo test -p sortlens-ui --lib` (406), `cargo test -p sortlens-mobile --lib` (137), `cargo xtask layers` (ok),
`cargo xtask snapshot` (exit 0, five goldens) and `cargo xtask mobile ios` (exit 0). Not passed here:
`cargo xtask screenshots` — 24 of its 30 scenes fail on this Mac, whose renderer is not CI's lavapipe and is
further from the committed frames than the harness's zero-failed-pixel tolerance; no baseline was written
(`git status` shows no PNG), and `snapshot`'s five goldens, the desktop Settings pair among them, are
unchanged — the evidence that the desktop layout did not move. Not run: the Android half of `cargo xtask
mobile` (no NDK on this machine). Next: SL-J11 phase 3's onboarding question (where are your photos, with `Set up later` falling back to
`Phone`), the connect flow's surfaces and the source chip with connection state; the Settings row is this tick's.

**Progress (2026-12-04, phase 3's first-run question).** A phone whose settings document does not exist yet now asks where
its photos are before the shell opens a library it chose. `UiState` gains `library_asked` — true in `UiState::new` and in
every host but the phone, so no desktop layout and no later phone launch moves — and the phone host sets it from
`prefs::first_run(&data_dir)`, the absence of `config.toml` read before anything opens or flushes it. The shell
(`crates/ui/src/shell.rs`) gains `source_question_page`, painted by `dialogs` and added to `phone_page_open` so the
grid stands down behind it: `Where are your photos?`, one sentence naming this phone's library, the computer's or both,
the same three `LibraryChoice` radios Settings uses (`This phone`, `My computer`, `Both`), the unpaired-computer rows
disabled behind the existing `Pair your computer from Send to desktop first.` note, and `Set up later`. The last row and
the page's close both ask for `SetLibrarySource { Phone, Phone }` — the library every build before the choice opened on —
so the question is never a dead end. The host's `SetLibrarySource` arm marks the question answered only after
`choose_source` opened the target: a refused folder leaves the question up beside its `The library could not be
opened: {error}` notice rather than dismissing it. An unanswered first launch falls back to the same `Phone` the migration
records once the document exists; the question is asked once per document, and `Set up later` is that fallback by name.
Red first: `the_first_run_asks_where_the_photos_are_before_the_shell_reads_a_library` (the previous tree had no
`library_asked` field) paints the title over a shell that has stood down, proves the Welcome card is not painted behind
it, taps `Set up later` for `{ Phone, Phone }`, proves an unpaired `My computer` emits nothing while the pairing note is
up, and, with a pairing, taps it for `{ Server, Server }`; `a_first_run_is_the_launch_before_the_settings_document_exists`
pins the host's one-bit test — absent before the file, false after a flush. Three new strings, in all six catalogues:
`Where are your photos?`, the sentence about the two libraries, and `Set up later`. Files: `crates/ui/src/shell.rs`,
`crates/ui/src/i18n/{ar,ja,ko,th,vi,zh-TW}.tsv`, `apps/sortlens-mobile/src/{lib,prefs}.rs`, this section,
`docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: the full `cargo xtask ci` (exit 0), clippy on `sortlens-ui` and
`sortlens-mobile` with `--all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo test -p sortlens-ui --lib`
(407), `cargo test -p sortlens-mobile --lib` (138), `cargo xtask layers` (ok), `cargo xtask snapshot` (exit 0, five
goldens, so the desktop's published output did not move) and `cargo xtask mobile ios` (exit 0). Not passed here:
`cargo xtask screenshots` — 24 of 30 scenes fail on this Mac, whose renderer is not CI's lavapipe and is further from
the committed frames than the harness's zero-failed-pixel tolerance; no baseline was written (`git status` shows no
PNG), and the next CI run is that gate's proof. Not run: the Android half of `cargo xtask mobile` (no NDK on this
machine). Next: SL-J11 phase 3's connect flow (`discover`, fingerprint, code, test, done) and the source chip with
connection state, then phase 4's mirror driver.

**Progress (2026-12-04, phase 3's source chip names the open library and what the phone knows).** The phone's
canvas now carries the switcher the UX promised above the title: `library_source_chip` paints one line only in a
mode that `reads_server` and only `on_phone` — a phone-only setup and every desktop width paint nothing, so the
desktop layout and the existing phone goldens do not move. The label is `LibraryChoice::opened`'s word and, when that
is the computer's, the phone's last answer: `SendSurface::link` is a new `LinkState { Unpaired, Paired, Reachable,
Away }`, so a stored pairing with nothing asked this launch reads `My computer · not checked yet` rather than a
reachable computer nobody heard from. With `Both` the chip is the switch — a tap emits
`SetLibrarySource { mode: Both, active: other }`, and its hover and accesskit name say `Switch to …` — and with only
the computer configured it opens Settings' Library source section (`Open Settings`), where the setup can change. The
host (`apps/sortlens-mobile/src/send.rs`) fills the state from answers the wire already gives: `open` starts
Unpaired/Paired; a successful pairing, an answered page, a stored write and a refused write are Reachable; a read
nothing answered, a held write and a failed health test of the paired address are Away; a test of another address is
no answer about the pairing, and `forget` is Unpaired. A pairing is never painted as a connection on its own: until
SL-J11.4's sync asks the mirror, `not checked yet` is the honest line. Eight strings in all six catalogues
(`{library} · {state}`, the four states, `Switch to {library}`, `Open Settings` and the accessible
`Library source: {label}. {action}`); the chip is one Button in the accesskit tree, not a label beside a control.
Red first: `the_phones_canvas_header_names_the_library_it_reads_and_switches_it` did not compile against the
previous tree (no `SendSurface.link`, no `LinkState`); after the API existed its first painted run found no chip
because the test had not reported the home-indicator inset `on_phone` asks for, and with `safe_bottom = 34.0` it
walks Both/Phone → switch to Server, Server/Away → switch to Phone, Server-only → Settings, phone-only and desktop
→ no chip. `the_surface_says_reachable_only_after_the_computer_answered` pins the host: Paired → an answered page
Reachable → a closed port Away → another address leaves Paired → `forget` Unpaired. Files: `crates/ui/src/{shell,lib}.rs`,
`apps/sortlens-mobile/src/send.rs`, the six catalogues, this section and `docs/ROADMAP.md`. Gates: `cargo test -p
sortlens-ui --lib` (408), `cargo test -p sortlens-mobile --lib` (139), clippy on both with `--all-targets -- -D
warnings`, `cargo xtask layers`, the full `cargo xtask ci` (exit 0) and `cargo xtask snapshot` (exit 0, five goldens,
the desktop Settings pair among them). Not passed here: `cargo xtask screenshots` — 24 of its 30 scenes fail on this
Mac, whose renderer is not CI's lavapipe and is further from the committed frames than the harness's zero-failed-pixel
tolerance; no baseline was written (`git status` shows no PNG), and the five `snapshot` goldens are unchanged, which
is the evidence the desktop layout did not move. Failed on the machine: `cargo xtask mobile ios` — its
`cargo check -p sortlens-mobile --target aarch64-apple-ios` stopped with `No space left on device` while the disk
was at 100% (122 MB free); that is the machine, not the diff, and no cache another loop uses was deleted. Next: phase
3's connect flow — the first-run question's computer rows and Settings' source section should lead through discover,
fingerprint, code, test, done — then phase 4's mirror driver.

**Progress (2026-12-04, phase 3's connect flow opens from the first-run question).** The first run no longer
ends on a sentence that sends a person hunting for Settings: while nothing is paired, `Connect your
computer` stands where that note did, and it opens a phone page that paints the very form Settings' Send to
desktop section paints. `pairing_form` is that section's extracted body — find nearby desktops, address,
port, fingerprint (through the 64-hex check), Test connection, pairing code, Pair — so the two hosts cannot
drift. `connect_page` adds the page's own answer: the form and `Not now` while unpaired; once the host has
a pairing, the address and the copy note, and `Done`. Done returns to the question with the computer rows
open; the page chooses neither Server nor Both for the person, because only they know which of the two
libraries the first run should read. The question stands down while the page is up
(`!state.library_asked && !state.connect_open`), so the accesskit tree carries one page, not two;
`connect_open` joins `phone_page_open`, and Escape closes the page before the question. The page is
phone-only (`on_phone`) and the field defaults false, so the desktop layout, the five snapshot goldens and
the existing first-run test's shape do not move. One string (`Connect your computer`) in all six
catalogues; `Not now` and `Done` were already rows. Red first: with the door temporarily removed, the
new test fails at `one door from the question: []`; with it, it opens the page, fills the address and
code, sees `SendPair`, paints `Paired with 127.0.0.1:9`, taps Done, and taps `My computer` for
`{ Server, Server }`. The previous first-run test now asks for the door rather than the retired note.
Files: `crates/ui/src/shell.rs`, the six catalogues, this section, `docs/ROADMAP.md`, `docs/UX.md` and
`CHECKPOINT.md`. Gates: `cargo fmt --all -- --check`, clippy on `sortlens-ui` with
`--all-targets -- -D warnings`, `cargo test -p sortlens-ui --lib` (409), `cargo xtask layers`, the full
`cargo xtask ci` (exit 0), `cargo xtask snapshot` (exit 0, five goldens, unchanged) and `cargo xtask
mobile ios` (exit 0, now that the worktrees are gone and the disk has room). Not passed here:
`cargo xtask screenshots` — 6 passed and 24 of 30 failed on this Mac, whose renderer is not CI's
lavapipe; no baseline was written, no PNG is in `git status`, and the unchanged snapshot goldens are the
evidence the desktop layout did not move. Next: SL-J11.4's server read path (the mirror driver), so a
paired phone can fill the library the chip now opens. The lease could not be re-enabled this tick:
`update_scheduled_task` (with and without the project, and with `bindToCurrentThread: false`) and
`run_scheduled_task_now` each answered `parent_not_active` — the calling provider no longer owns an
active thread run — so the sources task remains disabled and one manual enable restores the loop.

**Progress (2026-12-05, SL-J11.4's background sync keeps the computer's mirror current).** The audit's
missing trigger is what this tick added: the mirror had a transport and a store, but nothing ever asked the
paired wire for the catalogue, so the Server source opened an empty library for good.
`apps/sortlens-mobile/src/sources.rs` gains `SourceManager::replace_mirror`. While this phone's library is
open it hands the snapshot to `mirror::write` directly. While the computer's mirror is the open catalog it
drops the engine first — `Engine::close` flushes the log but does not release the catalog's one writer —
writes, and opens the new mirror before returning; a refused snapshot opens the previous mirror again, so
a torn answer or one that would drop the mirror's held changes leaves the person reading the rows they had.
The host (`apps/sortlens-mobile/src/lib.rs`) starts one read at launch and one after a switch opens the
computer's source, both only when the recorded mode reads the computer; `poll_link` installs the answer and
notices `Synced {n} photo(s) from the computer` or `The computer’s library could not be synced: {error}`,
and a transport failure is left to the chip's `away`. The read is the existing
`DesktopLink::read_snapshot` worker, so no frame waits on the wire. Two strings in all six catalogues. Red
first: with `replace_mirror` removed the three new `sources` tests failed to compile (E0599) and pass now —
the phone library stays open and unwritten while the mirror fills; the open mirror's engine reads the new
rows (ratings 4 → 2, not the copy it held in memory); a torn snapshot and a held change each leave the old
mirror readable. Files: `apps/sortlens-mobile/src/{sources,lib}.rs`, the six catalogues, this section,
`docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: fmt, clippy on `sortlens-mobile --all-targets -- -D
warnings`, `cargo test -p sortlens-mobile --lib` (146), `cargo xtask layers`, full `cargo xtask ci`,
`cargo xtask snapshot` and `cargo xtask mobile ios`. Next: SL-J11.4's `last synced` line and lazy
byte-budgeted thumbnails and previews over the mirror, then the delta when the wire has one.

**Progress (2026-12-05, the chip and Settings date the computer's copy).** SL-J11.4's `last synced` line: the
copy the phone reads now says how old it is, from the mirror file's own date rather than a second record a
write could forget. `mirror::synced_at` answers the snapshot's modification time in the clock's own unit —
epoch seconds, so the shell never parses a filesystem time, and a clock set before 1970 reads as no mirror
yet. The host reads it at launch and again after every `SourceManager::replace_mirror` that succeeded, and
`UiState.library_synced` carries it to the shell, so a phone that has not reached the computer still says how
old its copy is. The source chip says `My computer · synced 3 min ago` where it said `not checked yet` or
`reachable`: the copy's age is the fact a person needs, and a pairing on its own has no date to paint.
`away` still wins over the date — that warning is about now — and Settings carries the copy's age in that
state. Settings' source note becomes `Last synced 3 min ago` once there is a copy, and keeps "The computer’s
library is a copy on this phone; it is empty until it has been synced." until then, so an unsynced phone never
reads a date it has not earned. Two strings in all six catalogues (`synced {age}`, `Last synced {age}`). Red
first: with `UiState.library_synced` and `mirror::synced_at` absent the three new tests did not compile
(E0609 on the field, E0432 on the function) and pass now —
`the_source_chip_dates_the_computers_copy` (a pairing with no sync is still `not checked yet`, a dated copy
reads `synced 3 min ago`, `reachable` does not replace the date, and `away` outranks it),
`the_source_note_dates_the_computers_copy_once_it_has_synced` (the empty-copy sentence until a sync, then
`Last synced 3 min ago` and `Last synced 2 h ago`) and `the_mirror_dates_itself_in_epoch_seconds` (no mirror
is no date; one write dates it within the clock's second). Files: `crates/ui/src/shell.rs`, the six
catalogues, `apps/sortlens-mobile/src/{lib,mirror}.rs`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`.
Gates: `cargo fmt --all` clean, clippy on `sortlens-ui` and `sortlens-mobile` with
`--all-targets -- -D warnings` (exit 0), the full `cargo xtask ci` (exit 0 — `cargo test -p sortlens-ui
--lib` 411, `cargo test -p sortlens-mobile --lib` 147, `cargo xtask layers` and the rest of that run
green), `cargo xtask snapshot` (exit 0, five goldens unchanged) and `cargo xtask mobile ios` (exit 0). Not
passed here: `cargo xtask screenshots` — 24 of its 30 scenes fail on this Mac, whose renderer is not CI's
lavapipe and is further from the committed frames than the harness's pixel tolerance; no baseline was
written (`git status` shows no PNG). Not run: the Android half of `cargo xtask mobile` (no NDK on this
machine).
Next: SL-J11.4's lazy byte-budgeted thumbnails and previews over the mirror, then the delta when the wire has
one.

**Progress (2026-12-05, the computer's grid paints the pictures the wire sends).** SL-J11.4's other half: the
mirror's rows are the desktop's catalogue and none of their files exist on this phone, so every cell the
shell painted for the computer's library stood empty for good. The host now asks the paired wire for each
cell it paints, paints the answer, and keeps it in a cache of its own.

`crates/thumbs` gains the byte bound a folder of previews needs. `Cache::enforce_budget(budget)` walks the
buckets, sums what the tiers cost, and deletes the oldest — by modification time, then by name, so a folder
whose clock is coarser than the writes still has an order — until the folder fits, answering
`Pruned { removed, freed }`. The newest picture is never the one a trim takes: a tier larger than the whole
budget would otherwise be deleted the moment it was written, and the frame that asked for it would ask again
for a picture the folder cannot keep.

`crates/ui/src/thumbs.rs` gains the remote mode. `Thumbnails::remote(dir)` never decodes a path, so `get` and
`prefetch` record a `RemoteWant { id, key, size }` instead — deduped inside a frame and bounded at 512, drained
by `take_remote_wants(max)` in the order the cells were painted. `put_remote(ctx, key, size, &Thumbnail)`
paints what arrived *and* writes it into the folder the cache was built on; a folder that cannot be written
still paints, because the answer is in hand and dropping it would only make the cell ask again.
`remote_refused(key)` records the badge a file this phone cannot read already gets, with a reason the badge
does not paint, and `get` then stops asking for that row. `drop_textures()` gives the memory back while the
folder survives, and `PREVIEW_TIER_FLOOR` (the shell's own 512) is exported so a host can tell a cell from a
preview without learning the shell's thresholds.

`apps/sortlens-mobile` is the host. `places::mirror_cache_dir` keeps the computer's tiers in
`Server/Cache/thumbs` — beside the mirror and inside neither catalogue — and `mirror::THUMB_BUDGET` bounds
them at 128 MiB. `App` gains a second `Thumbnails` (`mirror_thumbs`), the asks it made on each route
(`mirror_grid`, `mirror_focus`) and a count between trims; `show` hands the shell whichever cache the active
source reads, so the two libraries never share a tier. `ask_mirror` drains at most eight wants a frame and
sends a cell to the thumbnail route and the viewer's tier to the preview route through
`want_thumbnail`/`read_preview`, which now answer whether the wire took the ask; `land_wire_thumbnail` and
`land_wire_preview` file each answer under the size the cell asked for, and mark a refusal on both routes
(`send::thumbnail_refused` is what lets the grid forget an ask the desktop will not serve). A switch gives the
library it leaves its textures back, Clear local data clears this folder as well, and the folder is trimmed
every sixteen pictures. The badge's sentence is the catalogue's own, so no new string was needed.

Red first: with `Cache::enforce_budget`/`Pruned`, `Thumbnails::remote`/`take_remote_wants`/`put_remote`/
`remote_refused`/`drop_textures`, `places::mirror_cache_dir` and `send::wants_preview` absent, the new tests did
not compile (E0599, E0425, E0422) and pass now. A folder past its budget drops its oldest picture and keeps
the newest, and a folder inside it is left untouched (`crates/thumbs`). A remote cell asks the computer once
within a frame, queues no local decode, and is not a failure; a scroll faster than the wire leaves a backlog
of 512 with the newest cells kept; the computer's picture is painted and the next launch finds it on disk; a
refusal is a badge that stops the asking; a switch drops the textures while the folder keeps them
(`crates/ui`). The computer's folder is its own and inside neither catalogue, and a tier at or above the
preview floor is a preview read rather than a cell (`apps/sortlens-mobile`).

Limits, named rather than hidden: the wire serves the thumbnail route at 320 px and the preview route at 1024
(`REMOTE_THUMB_EDGE`, `PREVIEW_EDGE`), so a cell that asks for more is painted from those pixels under the
size it asked for; the mirror's detail view has no histogram yet, because the bars are measured from a file
and this pass does not measure the bytes it already decodes; and one picture is in flight at a time, so a
mirror grid fills one cell per round trip. The last two are the wire's and the shell's own shapes, not this
slice's omissions.

Files: `crates/thumbs/src/lib.rs`, `crates/ui/src/{thumbs,lib}.rs`,
`apps/sortlens-mobile/src/{lib,mirror,places,send}.rs`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`.
Gates: Gates: `cargo fmt --all` clean; clippy on `sortlens-thumbs`, `sortlens-ui` and `sortlens-mobile` with
`--all-targets -- -D warnings` (exit 0); `cargo test` for those three crates (30, 416 and 149 passed); the full
`cargo xtask ci` (exit 0, its `xtask docs` gate included); `cargo xtask snapshot` (exit 0, five published
outputs unchanged); `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` — no painted frame
changed (the only shell-crate change is the cache behind the cells) — and the Android half of `cargo xtask
mobile`, this machine having no NDK.
Next: the mirror's histogram from the bytes it already decodes, a delta when the wire has one, then the rest
of SL-J11.5's write path.

**Progress (2026-12-05, the mirror measures the pixels the wire sends).** SL-J11.4's histogram: the phone's Info
sheet now counts the bars for the computer's photographs from the picture the paired wire lands, because none of
that library's files are on this phone to decode. Before this the sheet said `No preview to measure` for every
photograph in the computer's library, and it was wrong twice: the sentence was painted while the picture was on
its way, and it stayed painted once the picture arrived. `crates/ui/src/thumbs.rs`'s `put_remote` inserts
`Histogram::from_thumbnail` as it files the answer, so a cell's 320 px read and the viewer's 1024 px read each
measure the pixels they carried, in the same 64 Rec. 601 bins the local decode makes; `drop_textures` still gives
the bars back with the textures a switch releases. `histogram_pending` in remote mode now answers "still coming"
while the wire may still send the picture and "no" once it has refused, so a refusal paints the note instead of a
wait with no end. Red first, and each half was proved on its own by reverting only its implementation: without the
pending rule `the_mirrors_histogram_is_measured_from_the_picture_the_wire_sends` failed at `the picture is on its
way` and `the_phones_info_sheet_measures_the_computers_photograph` failed on the sheet's spoken tree carrying
`No preview to measure`; with the pending rule back and `put_remote` still unmeasured the same two failed at
`the answer is measured as it is filed` and at `64 bars are painted …: 7 rects before, 7 after`. Both pass now, and
`a_refused_picture_is_not_a_histogram_still_on_its_way` holds the refusal half of the rule.
Corrected here: this section's previous note and `Thumbnails::remote`'s own comment said the next launch reads the
folder instead of asking again. It does not — `get` never reads the cache folder in remote mode — so a relaunch
asks the wire again; the folder is still where every answer the phone has paid for is kept and `enforce_budget`
still bounds it in bytes, but reading it back needs an off-frame decode and is the next slice, not a claim.
Files: `crates/ui/src/{thumbs,shell}.rs`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. No new string.
Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p sortlens-ui --all-targets -- -D warnings` (exit 0);
`cargo test -p sortlens-ui --lib` (419 passed); the full `cargo xtask ci` (exit 0, its `xtask docs`, `layers`,
`a11y`, `templates` and `workflows` gates included); `cargo xtask snapshot` (exit 0, five published outputs
unchanged); `cargo xtask mobile ios` (exit 0). Not passed here: `cargo xtask screenshots` — 24 of its 31 scenes
fail on this Mac's renderer, the same known gap this section recorded before, and no baseline was written (its
scene set paints no mirror library, so no frame this slice changed is in it). Not run: the Android half of
`cargo xtask mobile`, this machine having no NDK.
Next: reading the mirror's folder back on a launch — an off-frame decode, so the first frame after a relaunch is
not another wire read — then a delta when the wire has one, then the rest of SL-J11.5's write path.

**Progress (2026-12-05, the mirror's kept picture is read back on the launch after it was paid for).**
SL-J11.4's read-back: `Thumbnails::remote` filed every picture the computer sent into
`Server/Cache/thumbs`, but `get` never read that folder back, so a relaunch asked the wire again for pixels the
phone already had. A painted cell whose tier is on disk now asks the decode workers for it — one stat on the frame,
the file read off it — and only a tier the folder does not hold becomes a wire ask; `prefetch` takes the same
path, so the next photograph is warmed from the folder too. The kept copy's histogram arrives with the decode, so
the Info sheet's bars survive the relaunch, and a copy that no longer reads (a trim took it, or the file is
damaged) is deleted and the wire asked again on the next frame, rather than becoming a badge that pins a picture
the computer would still send. This supersedes the "Corrected here" paragraph above: the folder is read now.
Fail-then-pass: `the_mirrors_kept_picture_is_read_back_on_the_next_launch` was red at `the kept copy became a
texture` (left 0, right 1) and `a_kept_picture_that_no_longer_reads_asks_the_wire_instead_of_a_badge` was red at
`the file that could not be read is dropped, not kept as a trap`; both pass, and the `sortlens-ui` lib suite
reads 421, from 419. Files: `crates/ui/src/thumbs.rs`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. No
new string. Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p sortlens-ui --all-targets -- -D warnings`
(exit 0); `cargo test -p sortlens-ui --lib` (421 passed); the full `cargo xtask ci` (exit 0, its
`xtask docs`, `layers`, `a11y`, `templates` and `workflows` gates included); `cargo xtask snapshot` (exit 0,
five published outputs unchanged); `cargo xtask mobile ios` (exit 0). Not run here: `cargo xtask screenshots` —
24 of its 31 scenes fail on this Mac's renderer, the known gap this section recorded before, and its scene set
paints no mirror library, so no frame this slice changed is in it. Not run: the Android half of
`cargo xtask mobile`, this machine having no NDK. Next: the delta when the wire has one, and a tier above the
route's own edge, then the rest of SL-J11.5's write path.

**Progress (2026-12-05, a preview above the wire's edge is asked and filed at the edge).** SL-J11.4's
last named item: the shell's viewer asks `PREVIEW_TIER` (2000) of every library, but the computer's
`/thumb` route serves at most 1024 (`THUMB_MAX_EDGE = sortlens_thumbs::DETAIL`), which is also the phone's
`PREVIEW_EDGE`. The preview read already asked the wire at 1024, but the answer was filed under the size
the cell asked for, so the mirror's folder kept a 1024 px picture under a 2000 px name and the next
launch read it back as a tier the wire never sent. `Thumbnails::remote` now takes that edge and clamps
every ask and every answer to it: the want the host carries is `size: 1024`, `put_remote` files the
answer at 1024, and the viewer's 2000 ask is painted from the edge's texture with the tier it actually
holds, so a second ask finds it instead of asking the wire again. A local library still decodes whatever
it is asked for — the clamp is remote-only. The host passes `send::PREVIEW_EDGE`, the same
`sortlens_thumbs::DETAIL` the server's route bounds itself by, so one constant remains the wire's edge.
No new string. Fail-then-pass: with the clamp reduced to `size`,
`a_tier_above_the_wires_edge_is_asked_and_filed_at_the_edge` failed at `the wire is asked for the
largest edge its route serves, not a tier it would refuse` (left `RemoteWant { id: PhotoId(1), key: 42,
size: 2000 }`, right `size: 1024`) and passes now — it asks 1024, files a 2000-sized answer at 1024, paints
it at 1024, and proves the folder holds 1024 and not 2000. The `sortlens-ui` lib suite reads 422, from 421.
Files: `crates/ui/src/{thumbs,shell}.rs`, `apps/sortlens-mobile/src/lib.rs`, this section,
`docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: `cargo fmt --all -- --check` clean; clippy
`-p sortlens-ui -p sortlens-mobile --all-targets -- -D warnings` (exit 0); `cargo test -p sortlens-ui
--lib` (422); the full `cargo xtask ci` (exit 0, its `xtask docs`, `layers`, `a11y`, `templates` and
`workflows` gates included); `cargo xtask snapshot` (exit 0, five published outputs unchanged); `cargo
xtask mobile ios` (exit 0). Not passed here: `cargo xtask screenshots` — 6 passed, 24 failed and 1 ignored
on this Mac's renderer, the long-recorded gap, and no baseline was written. Not run: the Android half of
`cargo xtask mobile`, this machine having no NDK. Next: SL-J11.5's write path (rate, flag, label, tag,
collection through the allow-list and `pending.rs`); the delta waits on a change feed the wire does not
have, so the launch/switch snapshot is SL-J11.4's sync.

**Progress (2026-12-05, a write from a page the desktop has left is refused and the page is read again).**
SL-J11.5's first rung, the optimistic-concurrency claim on the remote write path. `RemotePage` now carries
the catalogue revision the engine stamps on every `library.page` answer, and the viewer's
rate/flag/label/keyword worker sends it back as `expect` on `photo.rate`, `photo.flag`, `photo.label` and
`photo.keyword`. A desktop that has moved past that revision answers 409 (`Error::StaleRevision` through
`apps/sortlens-server/src/api.rs`) instead of overwriting an edit nobody saw, and the phone treats the 409
as a reconcile rather than a lost write: it says the desktop's own sentence, holds no change (there was
none to hold), and asks again for the page it holds the question for, so the next frame paints the
computer's newer row. Four bounds keep the claim honest. A page restored from the launch cache is not a
read this launch made, so it makes no claim. A write the desktop stored clears the held page's revision,
because the rows are then the phone's optimistic copy rather than a state the desktop can vouch for. A
held change flushes with no `expect` at all: its intent predates every answer the desktop has given since,
and refusing it would silently drop a person's rating rather than defend one. A wire that carries no `rev`
leaves the page at 0, which claims nothing. No new string. Fail-then-pass: with the worker's four calls
passing `None` again, `a_write_from_a_stale_page_is_refused_and_the_page_is_reread` failed at `the
revision the page was read at` (left `Null`, right `7`) and passes now — the wire carries `expect: 7`, the
409 is the person's sentence, the queue stays empty, and the re-read lands `rev: 9` with the computer's
five stars. `crates/remote`'s `a_write_can_carry_the_revision_it_read` proves the client's half: the key
present for `Some(7)`, absent for `None`, and the 409 surfaced as `ClientError::Server { status: 409, .. }`.
Files: `crates/remote/src/client.rs`, `apps/sortlens-mobile/src/{send,page_cache}.rs`, this section,
`docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: `cargo fmt --all -- --check` clean; clippy
`-p sortlens-remote -p sortlens-mobile --all-targets -- -D warnings` (exit 0); `cargo test -p sortlens-remote
--lib` and `cargo test -p sortlens-mobile --lib` (exit 0); the full `cargo xtask ci` (exit 0, its `xtask
docs`, `layers`, `a11y`, `templates` and `workflows` gates included); `cargo xtask snapshot` (exit 0, five
published outputs unchanged); `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` — no UI
file changed this tick, and this Mac's renderer still fails 24 of the 31 scenes recorded in the previous
note. Not run: the Android half of `cargo xtask mobile`, this machine having no NDK. Next: SL-J11.5's
remaining writes — the collection allow-list, staged cull syncing with the server-side delete scope behind
a confirmation naming the count and destination, the audit entry and the undo receipt.

**Progress (2026-12-05, the computer's library files a collection membership on the computer).**
SL-J11.5's second rung, the collection allow-list on the write path. The gap was in the shell, not the wire:
`Add to Collection` called `engine.add_to_collection` wherever the person was, and with the computer's
library open that engine is the mirror. The member landed in this phone's copy, the computer never learned
it, and `mirror::write` refuses to replace a mirror holding local changes, so the next sync would have
said the copy had changes and kept the stale catalog on screen. Both call sites — the selection page's
`Add to Collection` and the grid cell's menu — now go through one helper that reads which library is open:
this phone's own library writes the engine exactly as before, while the computer's mirror pushes
`Action::AddToCollectionRemote(ids, collection)` and writes nothing. The host answers it through
`Client::add_to_collection`, the registry's own `collection.addTo` (already `Ready` in the allow-list
under the `annotate` scope): every selected row in the one call, the collection's id, and no `expect` —
the mirror holds the computer's rows, not a page this launch read, so it claims no revision. `DesktopLink`
keeps the writes in flight in `collecting`, answers each one on the frame loop (`poll_collection`) and
repaints while one is out. A stored write is the host's `Added to collection` notice followed by
`sync_mirror()`, so the collection paints the rows the computer now holds rather than a copy changed
locally; a refusal is `The collection was not changed: {reason}`. Four bounds keep it honest. A link with
no pairing refuses at the tap instead of pretending. An empty selection refuses. A transport failure is a
refusal, not a held edit: this build holds no collection write in `pending.rs`, and the note says so
rather than promise a retry that would never come. And a count of zero from the desktop — every row already
a member — is a stored write, because the membership the person asked for is the one the computer has. Two
new strings, each in all six catalogues: `The collection was not changed: {reason}` and `No photographs
are selected`. Fail-then-pass: red first against the previous build (`E0599` for the missing
`Client::add_to_collection` and the link's three methods, `E0425` for the shell's routing helper), then
`crates/remote`'s `a_remote_collection_add_names_the_rows_and_the_revision` (61 in the lib suite), the
link's `a_remote_collection_add_is_a_write_the_desktop_confirms` against a fake desktop that captures
`(method, params)` (151 in the mobile lib suite) and the shell's
`the_computers_library_adds_to_a_collection_on_the_computer_not_on_its_copy` (423 in the UI suite) pass.
Files: `crates/remote/src/client.rs`, `crates/ui/src/shell.rs` and the six `i18n` catalogues,
`apps/sortlens-mobile/src/{send,lib}.rs`, `apps/sortlens/src/main.rs` (the desktop's never-sent arm),
this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: `cargo fmt --all -- --check` clean; clippy
`-p sortlens-remote -p sortlens-mobile -p sortlens-ui --all-targets -- -D warnings` (exit 0); `cargo test
-p sortlens-remote --lib` (61 passed), `cargo test -p sortlens-mobile --lib` (151 passed) and `cargo test
-p sortlens-ui --lib` (423 passed); the full `cargo xtask ci` (exit 0, its `xtask docs`, `layers`,
`a11y`, `templates` and `workflows` gates included); `cargo xtask snapshot` (exit 0, five published
outputs unchanged); `cargo xtask mobile ios` (exit 0). The worktree on this external volume had again left
AppleDouble `._*` files beside every tracked file, and `icons`' own catalog test read them as extra
icons; they were removed (ignored, untracked metadata, none of it work). Not run: `cargo xtask
screenshots` — the shell change routes an action and paints nothing new, and this Mac's renderer still
fails 24 of the 31 scenes recorded before. Not run: the Android half of `cargo xtask mobile` (no NDK on
this machine). Next: SL-J11.5's remaining writes — staged cull syncing with the server-side delete scope
behind a confirmation naming the count and destination, the audit entry and the undo receipt — and a held
collection write in `pending.rs`, so a membership the wire cannot carry waits instead of refusing.

**Progress (2026-12-05, a collection membership the wire cannot carry waits instead of refusing).**
SL-J11.5's held collection write, the gap this section's own last note named: `Add to Collection` on a
mirror the desktop could not be reached for was said as a refusal and dropped — `pending.rs` held
annotations and nothing else, so there was no honest place to keep it. Now there is. `pending.rs` gains
`CollectionWrite { collection, ids }` with `merge` (a later add of the same collection joins the held one
row by row, no duplicates, the order the person tapped), `Snapshot.collections` behind
`#[serde(default)]` so a queue written before this build still opens, `MAX_COLLECTIONS = 8`, and a
`bounded()` that drops the oldest collection exactly as it drops the oldest edit. `DesktopLink` keeps the
held memberships in `collections: VecDeque<pending::CollectionWrite>`: `with_page_cache` reads them back,
`remember_edits` writes them beside the annotations, a pairing change or `forget` empties them so a
membership naming one library's rows can never be replayed against another. `add_to_collection` splits its
worker into `spawn_collection`, so the retry path and the first tap send the same call. The Held arm of
`poll_collection` now holds and answers `AnnotationOutcome::Held` instead of refusing; the Stored arm
spends what it covered (`spend_collection`: a held membership of the same collection that names no further
row leaves the queue, one naming rows this write did not send stays minus the rows just stored); and
`flush_edits` asks the annotations first, then the oldest held collection, one write at a time. The shell
says it plainly: `Held for the computer; it goes when it answers`, one new string in all six catalogues.
Fail-then-pass: red with the hold removed from `hold_collection` (`assertion left == right failed: and the
phone says it is holding one`, 0 against 1, exit 101), then `send`'s
`a_collection_the_desktop_cannot_take_is_held_and_goes_when_it_answers` — two taps meet an away desktop,
the membership is held twice and merges 4/7 with 7/9 into [4, 7, 9], a relaunch reads it back from the
file, the next answered frame sends `collection.addTo` once and the queue empties — and `pending`'s
`a_held_collection_round_trips_and_merges_the_rows_it_names`,
`an_older_queue_without_a_collection_still_reads` and
`the_queue_keeps_the_newest_collections_and_no_more`. Files: `apps/sortlens-mobile/src/{pending,send,lib}.rs`,
the six `crates/ui/src/i18n` catalogues, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates:
`cargo fmt --all` clean; clippy `-p sortlens-mobile -p sortlens-ui --all-targets -- -D warnings` (exit 0);
`cargo test -p sortlens-mobile --lib` (155 passed) and `cargo test -p sortlens-ui --lib i18n::` (6 passed);
the full `cargo xtask ci` (exit 0); `cargo xtask snapshot` (exit 0); `cargo xtask mobile ios` (exit 0). Not
run: `cargo xtask screenshots` — the change paints one existing notice path differently and adds no new
scene, and this Mac's renderer still fails 24 of the 31 scenes recorded before. Not run: the Android half of
`cargo xtask mobile` (no NDK on this machine). Next: SL-J11.5's remaining write — staged cull syncing with
the server-side delete scope behind a confirmation naming the count and destination, the audit entry and the
undo receipt.

**Progress (2026-12-05, the computer will not delete an original for a phone holding only the cull scope).**
SL-J11.5's server-side delete scope, the half this section's last note named next. The wire gains
`Permission::Delete` (id `delete`, last in `Permission::ALL` so a token file still rewrites stably) and three
rows: `photo.delete`, `library.deleted` and `library.restoreBatch` — the delete, the receipt of what it moved
and the undo that puts it back. `library.deleted` used to be a Read row, so a phone could read the bin but
nothing could fill it; it is the delete scope's now, because a bin a token cannot produce is not a bin it should
be reading. `Permissions.delete` is `#[serde(default)]`, so a token file written before the scope existed reads
as *not* holding it rather than as holding everything. The server's `--allow` parser and `--help` name `delete`,
and a pairing that does not name it gets `granted_by_default()` — read, upload, annotate, cull — so no phone is
handed the scope by installing; `--allow delete` is the one way in. The second half is the rule the product
note has asked for since Phase 0: a cull applied from the wire stages only. `cull.apply` with `tag` is the cull
scope's, and `trash` or `move` is refused in `api.rs` before the engine is asked, with a sentence naming the
scope that would allow it — so a phone paired for the cull session cannot empty a folder by tapping Apply, while
a device granted `delete` moves with `photo.delete`, reads the batch back from `library.deleted` and restores it
with `library.restoreBatch`. The engine's own audit entry and `DeletedBatch` receipt are what the undo reads;
no new audit format was needed.
Fail-then-pass: red with the staging rule removed (`assertion left == right failed: a moving cull needs the
delete scope: {"ok":true,"result":{"applied":1,"failed":0,"rev":4}}`, 200 against 403), then
`a_cull_applied_over_the_wire_stages_and_never_moves_a_file` and
`deleting_a_photograph_needs_the_delete_scope_and_the_receipt_restores_it` — two processes, a real pair, the
refusal naming the scope, the `tag` apply leaving the file, the granted `move` into the library's own reject
folder and the receipt putting the original back at its path. `tokens`'
`deleting_the_computers_originals_is_a_scope_of_its_own` pins the older-file default and that the scopes imply
one another nowhere. Files: `crates/remote/src/{allowlist,tokens}.rs`, `apps/sortlens-server/src/{api,main}.rs`,
`apps/sortlens-server/tests/loopback.rs`, `apps/sortlens/src/sync.rs`, this section, `docs/ROADMAP.md` and
`CHECKPOINT.md`. No new string in the app and no phone crate touched, so the six catalogues are unchanged.
Gates: `cargo fmt --all` clean; clippy `-p sortlens-remote -p sortlens-server -p sortlens --all-targets
-- -D warnings` (exit 0); `cargo test -p sortlens-remote` (62 lib passed), `-p sortlens-server` (loopback 8
passed) and `-p sortlens` (25 passed); the full `cargo xtask ci` (exit 0); `cargo xtask snapshot` (exit 0, five
published outputs unchanged); `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` — nothing
is painted differently and this Mac's renderer still fails 24 of the 31 recorded scenes. Not run: the Android half
of `cargo xtask mobile` (no NDK on this machine).
Next: the phone's own half — the shell's Apply on the Server source asks the cull session for the staged
verdicts and, when the person asks for the originals removed, names the count and the destination before it
calls `photo.delete` with the delete scope, then shows the receipt's undo.

**Progress (2026-12-05, the phone's Apply on the computer's library is the computer's delete).**
SL-J11.5's phone half, the step the last note named. On the Server source the shell's Apply now carries
the ids the page staged (`Action::CullApplyRemote(mode, ids)` from `engine.cull().rejects()`),
so the host sends the batch this person judged and the mirror's own session is left exactly as it was.
The host's worker calls the wire's own `photo.delete` with `{ids, mode}` under the delete scope, and the
computer's applied/failed counts become `Applied {n} photo(s) on the computer`; a refusal — a pairing
without the scope — is the computer's own sentence, shown verbatim. Tag-only takes the same route with
`mode: "tag"` and still applies in one tap; the moving mode keeps the confirmation that names the count,
the bytes and the computer's Trash. Nothing new was added to the server: the `delete` scope,
`photo.delete`, `library.deleted` and `library.restoreBatch` landed in the previous note. The computer's
own `DeletedBatch` receipt records the batch; a `move`-mode batch is put back with `library.restoreBatch`,
while an OS-trash batch is restored from the computer's Trash, which is what the confirmation names. The
phone's own receipt surface is the next rung.
Fail-then-pass: `sortlens-mobile`'s `a_staged_cull_goes_out_as_photo_delete_with_the_pages_ids` (red: the
old sender asked `cull.apply` with a mode and no ids) and `sortlens-ui`'s
`the_computers_library_stages_its_cull_batch_on_the_computer_not_on_its_copy` (red: the action carried no
batch / the mirror applied locally). Files: `crates/ui/src/shell.rs`, `apps/sortlens-mobile/src/{lib,send}.rs`,
`apps/sortlens/src/main.rs`, the six `crates/ui/src/i18n/*.tsv` catalogues, this section and
`docs/ROADMAP.md`. Gates: `cargo fmt --all` clean; clippy `-p sortlens-ui -p sortlens-mobile -p sortlens
--all-targets -- -D warnings`; `cargo test -p sortlens-ui --lib`; `cargo test -p sortlens-mobile --lib`;
`cargo xtask layers`; `cargo xtask ci`; `cargo xtask snapshot`; `cargo xtask mobile ios`. Not run:
`cargo xtask screenshots` — the Server source's Apply page and its question paint one line and one button
this machine's renderer cannot record (24 of the 31 scenes still fail here), so the reference set was left
alone. Not run: the Android half of `cargo xtask mobile` (no NDK on this machine).
Next: the phone's receipt surface — read `library.deleted` back and show the batch, with "Put them back"
(`library.restoreBatch`) for a batch that was moved rather than OS-trashed — then SL-J11.6.

**Progress (2026-12-06, SL-J11.6's first rung: the page row carries the computer's content key).** The audit
found `Photo.key` — the scan's cheap identity over a file's head, tail and size — already in every
`library.page` row and in the mirror's snapshot, and the phone dropped it at the wire: `RemotePhoto` had
no field for it, so `RemoteRow` (the row the remote shelf paints) could not compare anything. `RemotePhoto`
gains `key: u64` with `#[serde(default)]` and `page_from_result` reads it, so a page cache written before
the field still opens and its rows read `0`, which matches no file; `RemoteRow` gains the same key, and
the host's `DesktopLink::remote` copies it into the row the shelf paints. Nothing is skipped yet: this is
the identity upload dedupe will compare, not the dedupe itself, and a send still uploads every selected
file. Fail-then-pass: `sortlens-remote`'s
`a_page_of_the_desktop_library_reads_into_rows_a_phone_can_paint` was red on `no field key on type
RemotePhoto` and is green with the keyed row carrying `1_234_567_890_123_456_789` while the sparse row
reads 0; `sortlens-mobile`'s `the_phone_reads_a_page_of_the_desktops_library` now asserts the painted row
carries `881_726_208_764_351_235` over the fake wire, the page-cache round-trip keeps its fixture's
key, and `a_page_cached_before_the_key_still_opens` proves a cache written before the field still opens
with the row's key at 0. Files: `crates/remote/src/client.rs`, `crates/ui/src/shell.rs`,
`apps/sortlens-mobile/src/{send,page_cache}.rs`, this section and `docs/ROADMAP.md`. Gates: `cargo fmt
--all` clean; clippy `-p sortlens-remote -p sortlens-ui -p sortlens-mobile --all-targets -- -D warnings`;
`cargo test -p sortlens-remote --lib`; `cargo test -p sortlens-ui --lib`; `cargo test -p sortlens-mobile
--lib`; `cargo xtask layers`; `cargo xtask ci`; `cargo xtask snapshot`; `cargo xtask mobile ios`. Not run:
`cargo xtask screenshots` — this slice changes no painting and the reference set still cannot be recorded
on this Mac (24 of the 31 scenes fail here). Not run: the Android half of `cargo xtask mobile` (no NDK on
this machine). Next: the dedupe itself — compare the keys a send is about to upload against the keys the
computer holds (the mirror's snapshot is the offline answer; a fresh read or a “which keys do you have?”
route is the honest live one), say the count before the send, then the `On server` badge.

**Progress (2026-12-06, SL-J11.6's badge rung: the phone's grid says “On server”).** The send's
answer now carries the fact the grid needed: `SendOutcome.on_server` is the sorted, deduplicated
set of content keys the desktop held (the skipped files) or verified as uploaded this run. The
phone's outcome handler calls `UiState::remember_on_server`; forgetting the desktop and clearing
local data call `forget_on_server`; `is_on_server` answers only while the phone's own library is
active, so the computer's own mirror never badges itself. The grid and the shelf pass it to
`photo_cell`. The same build stops the phone treating the Mac's roots as missing local volumes:
the offline-folder banner is suppressed while the computer's mirror is open, and a phone-folder
scan is refused there, so a `Documents` root cannot enter the mirror's ops log and block the next
sync. Tests: `sortlens-remote`'s `a_photograph_the_desktop_already_holds_is_not_sent_again` and
`a_desktop_without_the_dedupe_route_still_receives_every_file` pin the keys; `sortlens-ui`'s
`a_cell_says_the_computer_holds_it_only_in_the_phone_s_library` pins the phone-only badge. Files:
`crates/remote/src/send.rs`, `crates/ui/src/shell.rs`, `apps/sortlens-mobile/src/lib.rs`, this
section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Next: the per-item progress and Wi-Fi-only
options, then the offline compare against the mirror's snapshot.

**Progress (2026-12-06, main's red CI: one more flag than the workspace's argument bound).** No
SL-J11 phase advanced this tick: CI on `main` was red at `a256c44` (run 47626364605 — both
`ci (ubuntu-latest)` and `ci (macos-latest)` failed before their tests ran), and this loop's rule
makes fixing it the slice. The cause was the badge slice's own signature: `photo_cell_sized` in
`crates/ui/src/shell.rs` had grown an `on_server: bool` beside the `selected` flag and stood at
nine parameters, so `cargo clippy --workspace --all-targets -- -D warnings` stopped with `this
function has too many arguments (9/8)` at `shell.rs:10302` and neither CI job reached its tests.
The two flags now travel as one `CellFlags { selected, on_server }`; the painting helper takes
that value in place of its two booleans (9 → 8 parameters) and its `photo_cell` wrapper takes it
too (8 → 7), so the same wash, badge and selection stroke are painted from one value. Fail-then-
pass: the failing command was reproduced here with the runner's exact sentence and line span, and
the same command now exits 0; `a_cell_says_the_computer_holds_it_only_in_the_phone_s_library`
still paints `On server` for the run's answer and nothing for a cell it did not answer for.
Files: `crates/ui/src/shell.rs`, this section and `CHECKPOINT.md`; `docs/ROADMAP.md` needed no
change (no `SL-J11.x` row moved). Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p
sortlens-ui --all-targets -- -D warnings` (exit 0); `cargo test -p sortlens-ui --lib` (426
passed); the full `cargo xtask ci` (exit 0, its `xtask docs`, `layers`, `a11y`, `templates` and
`workflows` gates included); `cargo xtask snapshot` (exit 0, five published outputs unchanged).
Not run: `cargo xtask screenshots` — the helper's arguments moved and no scene paints
differently, and this Mac's renderer still fails the recorded scenes. Not run: `cargo xtask
mobile` — no phone-facing crate changed. Next: unchanged from the badge note — the per-item
progress and Wi-Fi-only options, then the offline compare against the mirror's snapshot.

**Progress (2026-12-04, Android's back key leaves the phone's page and viewer).** The phone's back was
read only as the iOS edge gesture's `UiState::system_back` or as Escape. Android's back is neither: winit
maps `AKEYCODE_BACK` to `Key::BrowserBack` and egui-winit passes that key through, and the shell had no
match for it, so pressing back on an Android phone did nothing at all. The handoff's app leans on the
platform's navigation stack; this app draws its own screens, so the key has to reach the same request the
gesture does. `crates/ui/src/shell.rs`'s `show` now folds a pressed `Key::BrowserBack` into `system_back`
before any screen reads the frame and consumes the press, leaving every desktop Escape path untouched (no
desktop carries that key). `apps/sortlens-mobile/src/back.rs`'s comment now records that Android's half is
this fold rather than a second bridge.

The same pass found the page half of the existing promise broken for the gesture too: the frame cleared
`system_back` whenever no photograph or desktop shelf was up, and it did so before `phone_page_open` could
answer it, so the iOS edge gesture closed the viewer and the shelf but not the Albums, Places, Settings or
other pages. The clear now leaves the request alone while a page is the screen, so one back closes the top
page and the shell behind it is painted for the next frame.

Fail-then-pass: `the_android_back_key_leaves_the_phone_page_and_the_viewer` was written first and failed
with `Android's back puts the Albums page away` at the absent fold; after the fold alone it failed at the
same assertion because the page reset still ate the request; with both changes it passes. It sends the exact
`egui::Event::Key { key: Key::BrowserBack, .. }` press and release pair winit's Android backend produces,
requires `Collections` on the Albums page before the press and `!state.phone_albums` after it, then taps
a cell, requires the viewer and requires back to land on the grid. The existing `system_back` tests (the
desktop shelf, the remote photograph, the album page) stay green.

Gates: `cargo test -p sortlens-ui --lib` (406), `cargo test -p sortlens-mobile --lib` (135),
`cargo clippy -p sortlens-ui -p sortlens-mobile --all-targets -- -D warnings`, `cargo fmt --all --
--check`, the full `cargo xtask ci` (exit 0), `cargo xtask snapshot` (five goldens, unchanged) and
`cargo xtask mobile ios` (exit 0). Not run: `cargo xtask mobile android` (this Mac has no NDK),
the iOS device pass (both iPhones report `unavailable`) and `cargo xtask screenshots` (no paint
changed). A simulator flow was attempted but did not pass: `maestro test` ran against the freshly built and
installed simulator app
twice — a 1%-to-90% swipe over 1200 ms on the Albums page and the same swipe on the viewer — and the
host's `UIScreenEdgePanGestureRecognizer` answered neither (both runs left the screen in place), so the
synthetic pan is not evidence the recognizer fired and no flow is committed; this probe does not separate a
synthetic-touch limitation from a host defect, and a real finger remains the test. The key itself is
exercised at the egui event boundary the host feeds, and the shared `system_back` path it enters is the one
the existing tests walk. The Android runner has not yet pressed the key for real; it is the first place that
can happen. Files: `crates/ui/src/shell.rs`, `apps/sortlens-mobile/src/back.rs`, this section
and `docs/ROADMAP.md`. Next: an Android device/emulator pass when an NDK is installed; SL-J11 phase 3
(the onboarding question and the source switcher) remains the active sources loop's slice, not this one's.

**Progress (2026-12-06, a send asks the computer which photographs it already has).** SL-J11.6's dedupe
rung. The wire gains one read: `library.keys`, a registry command whose answer is the subset of the asked
content keys the computer's library holds (`Engine::held_keys`, sorted, deduplicated; `0` is never held
because it is no identity, and a row whose file is missing is not held either, or a skip would keep the
bytes off the computer while its page says missing). The allow-list grants it under `read`, so a pairing
that can browse can ask it — no new permission, no second endpoint. The queue asks once for the whole run before the first byte:
`SendItem` gains `key`, which `items_for` fills from the phone's own `Photo.key`, and `Client::held_keys`
batches at `MAX_KEYS = 4096` so a large selection is still one comparison. A file the computer already
holds is not uploaded, is counted in `SendOutcome.skipped`, is marked finished in the progress report, and
— the point of the rung — is never added to `to_remove`, because nothing moved and the toggle's promise is
about a file that landed. The check is a courtesy, never a gate: a desktop older than the route still
receives every file, and the queue test pins that fallback. The phone's sentence gains
`; {n} already on the computer` in all six catalogue languages, the count in the reader's digits. A page
row cached before the key existed reads `0`, so it is sent rather than skipped on an identity it does not
have. Fail-then-pass: `sortlens-engine`'s `the_keys_command_answers_which_of_these_the_library_holds` was
red with `Invalid("unknown command: library.keys")` and is green with the held subset, the empty answer,
`0` matching nothing, a missing file excluded and a missing `keys` naming the argument; `sortlens-remote`'s
`a_photograph_the_desktop_already_holds_is_not_sent_again` proves one upload, `skipped == 1`, no removal
and progress reaching the total, and `a_desktop_without_the_dedupe_route_still_receives_every_file` proves
the fallback; `sortlens-server`'s paged test asks the real server and reads the scanned key back under a
read token; `sortlens-mobile`'s `the_items_come_from_the_catalog` now pins the key on every item and
`the_run_s_sentences_read_the_interface_language` pins the skip clause in English and Arabic. Files:
`crates/engine/src/{lib,command}.rs`, `crates/remote/src/{allowlist,client,send}.rs`,
`apps/sortlens-mobile/src/send.rs`, `apps/sortlens-server/tests/client.rs`,
`crates/mcp/src/examples.rs` (the worked `library.keys` call the coverage test demands), the six
`crates/ui/src/i18n/*.tsv` catalogues, the published golden
`apps/sortlens-cli/tests/golden/69 report as JSON.txt` (the registry's command count moves 105 → 106)
and `apps/sortlens-cli/tests/golden.rs`, whose stale-claim scan now skips the AppleDouble `._*` sidecars
an exFAT volume writes beside every golden (one `snapshot --update` on this Mac left 80, and the scan
counted them as orphaned goldens), this section and `docs/ROADMAP.md`. Gates: `cargo fmt --all -- --check`
clean; clippy `-p sortlens-engine -p sortlens-remote -p sortlens-mobile --all-targets -- -D warnings`
(exit 0); `cargo test -p sortlens-remote --lib` (66 passed), `cargo test -p sortlens-mobile --lib send::tests`
(33 passed), the full `cargo xtask ci` (exit 0), `cargo xtask layers` (exit 0), `cargo xtask snapshot` (exit 0)
and `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` — this slice paints no new scene
and the reference set still cannot be recorded on this Mac (24 of the 31 scenes fail here). Not run: the
Android half of `cargo xtask mobile` (no NDK on this machine).
Next: the `On server` badge on the page rows (the row already carries the key and a run now knows which
rows it skipped), then the Wi-Fi-only and per-item progress options, then the same compare against the
mirror's snapshot while offline.

**Progress (2026-12-06, with the computer away, its last copy still badges what it holds).** SL-J11.6's
offline compare. `mirror::held_by_mirror` answers which of this phone's keys the computer's last snapshot
holds with no wire: it reads `Server/Library/snapshot.json` and opens it with `Engine::open_memory` — the
same parse `mirror::write` already proves before replacing a copy — then asks `Engine::held_keys`. A phone
with no copy, or one this build cannot read, answers nothing rather than claiming the computer holds
everything. `App::remember_mirror_held` asks that question at launch, after a successful sync (the fresh copy
is the newest answer) and on a switch back to this phone's library, and only while this phone's library is
open and a pairing exists: the computer's own catalog is never badged as being on the computer, and a
forgotten desktop does not keep a badge from a copy nothing pairs with. A run's answer stays a union, never
cleared by a sync, because a file sent after the last sync is still the computer's until a copy proves
otherwise. Fail-then-pass: `sortlens-mobile`'s `the_mirror_answers_which_phone_keys_the_computer_holds` was
red with `E0425: cannot find function held_by_mirror` and is green with both keys held after a write, `0`
and an absent key not held, and a phone with no mirror claiming nothing. Gates: `cargo fmt --all -- --check`
clean; `cargo clippy -p sortlens-mobile --all-targets -- -D warnings` (exit 0); `cargo test -p
sortlens-mobile the_mirror_answers_which_phone_keys_the_computer_holds` (1 passed, 160 filtered); `cargo
xtask ci` (exit 0, `docs`/`layers`/`a11y`/`templates`/`workflows` included); `cargo xtask snapshot`
(exit 0, five goldens unchanged); `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` —
this slice paints no new scene and the reference set still cannot be recorded on this Mac (24 of 31 scenes
fail here). Not run: the Android half of `cargo xtask mobile` (no NDK here). Files:
`apps/sortlens-mobile/src/mirror.rs`, `apps/sortlens-mobile/src/lib.rs`, this section and
`docs/ROADMAP.md`. Next: `main` at `550babb` is red on `ci (windows-latest)` (run 47628085370) —
`shell::tests::the_ai_settings_section_gates_install_behind_consent` failed at `shell.rs:36443` ("the
manifest's models are listed") while every other job passed — so repairing that is the next tick's slice;
then SL-J11.6's Wi-Fi-only and per-item progress options, the last named items before SL-J11.7's Both-mode
extras.

**Progress (2026-12-06, the run's bar moves by the bytes the computer has).** SL-J11.6's per-item
progress. `Client::upload_with_progress` reports how many of one file's bytes the desktop has acknowledged
— the end of each ranged chunk as it lands, the whole file for a one-shot upload, and the server's own count
on a resumed transfer so the bar never falls back. `SendQueue` publishes it as `SendReport::sent`/`size`
for the photograph in flight and clears both between photographs and when the run ends; `SendSurface`
carries the pair, and Settings → Send to desktop paints a 220-point bar above Stop labelled from
`sortlens_core::format_bytes` (`524 kB / 614 kB`), so a large file on a slow link moves between the
queue's whole-item counts. The text is a byte measure, not a sentence, so no catalogue row was added.
Fail-then-pass: `sortlens-remote`'s `the_report_names_the_photograph_s_bytes_while_they_land` was red
with `E0599` (no `start_delayed`) and `E0609` (no `sent`/`size`) and is green with a delayed fake
desktop acknowledging the first 512 kB of a 600 kB file, the report naming that count and the whole size
while the file is on the wire, and a finished run carrying neither; `sortlens-ui`'s
`the_send_section_pairs_sends_and_forgets` was red on the missing surface fields and is green with
`524 kB / 614 kB` painted beside the run. Gates: `cargo fmt --all -- --check` clean; clippy on
`sortlens-remote`, `sortlens-ui` and `sortlens-mobile` with `--all-targets -- -D warnings` (exit 0);
`cargo test -p sortlens-remote --lib` (67 passed), `cargo test -p sortlens-ui --lib` (426 passed) and
`cargo test -p sortlens-mobile --lib send::tests` (33 passed); `cargo xtask ci` (exit 0, including
`layers`, `docs`, `a11y` and `workflows`); `cargo xtask snapshot` (5 passed, every published output
unchanged); `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` (no new scene, and this
Mac's renderer still fails 24 of the 31 recorded scenes) and the Android half of `cargo xtask mobile` (no
NDK here). Files: `crates/remote/src/{client,send}.rs`, `crates/ui/src/shell.rs`,
`apps/sortlens-mobile/src/send.rs`, this section, `docs/ROADMAP.md` and `docs/UX.md`. Next: SL-J11.6's
Wi-Fi-only choice, the last named item before SL-J11.7's Both-mode extras.

**Progress (2026-12-06, a large send can wait for Wi-Fi).** SL-J11.6's last named item, the Wi-Fi-only
choice. `apps/sortlens-mobile/ios/main.m` now observes the phone's path with Network.framework
(`nw_path_monitor_create`, one update handler) and hands Rust one integer — 0 no answer, 1 Wi-Fi,
2 cellular, 3 another satisfied link — through `sortlens_mobile_network_kind`; the monitor starts before
`sortlens_ios_main()` so the first frame already knows, and `Network` joins the final link's frameworks.
`apps/sortlens-mobile/src/network.rs`'s `Kind` decodes that integer (`from_code`, where a code this
build does not know is no answer, never Wi-Fi), `allows` refuses only a known cellular link so an unknown
or wired path never invents a block, and `Kind::surface` gives the shell the same answer. `SendNetwork`
joins the send section's state: the section paints **Wi-Fi only** only where the platform reports a link,
paints "Wi-Fi only is on; this send waits until you are on Wi-Fi" and disables Send on a metered one, and
hands `Action::SetSendWifiOnly` to the host. `DesktopPrefs.wifi_only` stores the choice, `apply` holds
it before the first frame, `remember_wifi_only` writes it, `save_link` carries it through a new pairing
rather than resetting it, and the host checks `network::allows` again on `SendToDesktop` so a frame
painted before the phone changed networks starts nothing. Three strings, rows in all six catalogues.
Fail-then-pass: `sortlens-ui`'s `the_send_section_pairs_sends_and_forgets` was red with `E0609` (no
`send_wifi_only`/`send_network`), `E0433` (no `SendNetwork`) and `E0599` (no `SetSendWifiOnly`),
and is green with the row offered on a reported link, the metered button starting nothing and saying why,
the same tap sending on Wi-Fi, and the checkbox handing off the choice while an unknown link paints no
row; `sortlens-mobile`'s `the_wifi_only_choice_is_remembered_and_applied` and
`only_a_mobile_link_holds_a_wifi_only_send`, and `xtask`'s
`the_host_reports_the_kind_of_network_the_phone_is_on`, cover the round trip, the decode and the host's
monitor. Gates: `cargo fmt --all -- --check` clean; clippy on `sortlens-ui`, `sortlens-mobile`,
`sortlens` and `xtask` with `--all-targets -- -D warnings` (exit 0); `cargo test -p sortlens-ui --lib`
(426 passed) and `cargo test -p sortlens-mobile --lib` (163 passed); `cargo xtask ci` (exit 0, including
`layers`, `docs`, `a11y` and `workflows`); `cargo xtask snapshot` (5 passed, every published output
unchanged); `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` — no recorded scene
opens the phone's send section and this Mac's renderer still fails 24 of the 31 recorded scenes; the
Android half of `cargo xtask mobile` (no NDK here), where the host reports `Unknown` and the row is
honestly hidden until an Android observer exists. Files: `apps/sortlens-mobile/src/network.rs`,
`apps/sortlens-mobile/ios/main.m`, `apps/sortlens-mobile/src/{lib,prefs,secret,send}.rs`,
`apps/sortlens/src/main.rs`, `crates/ui/src/{shell,lib}.rs`, the six catalogues, `xtask/src/ios.rs`,
this section, `docs/ROADMAP.md`, `docs/UX.md`. Next: SL-J11.7's Both-mode extras (owner opt-in) are the
last phase before SL-J11.8's connectivity hardening.

**Progress (2026-12-06, a launch that found the computer asleep asks again).** SL-J11.8's reconnect rung.
Phase 7 is the owner's opt-in and no opt-in is recorded in this section or `CHECKPOINT.md`, so this tick
took phase 8's first non-opt-in item instead of copy or move between sources.
`apps/sortlens-mobile/src/mirror.rs` gains `Reconnect`: a refused `library.snapshot` read schedules the
next ask five seconds later, then ten, twenty, forty and a minute at most; a read that lands starts the
wait over; `taken` consumes a pending ask before it is made, so no frame starts a second read.
`apps/sortlens-mobile/src/lib.rs` holds one on the app; `poll_link` schedules the wait when the wire
refuses, starts the next read when it is due — asking for a repaint at that moment rather than every
frame — and clears the schedule when the source stops reading the computer, the pairing is forgotten or
the link holds no token. A phone launched behind a sleeping computer now fills the mirror when that
computer comes back instead of staying `Away` until the person switches sources.
Fail-then-pass: `sortlens-mobile`'s `a_launch_that_found_the_computer_asleep_asks_again_with_backoff`
was written before the type existed; on the tree without it the test module is red with `E0432` (no
`Reconnect` in `mirror`), and it is green with the first wait at five seconds, the doubling, the
one-minute cap, the in-flight ask consuming the pending time, and a landed read starting over. Files:
`apps/sortlens-mobile/src/{lib,mirror}.rs`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates:
`cargo fmt --all -- --check` clean; clippy on `sortlens-mobile` with `--all-targets -- -D warnings`
(exit 0); `cargo test -p sortlens-mobile --lib` (164 passed); `cargo xtask ci` (exit 0, including
`layers`, `docs`, `a11y` and `workflows`); `cargo xtask snapshot` (5 passed, every published output
unchanged); `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` — nothing paints
differently and this Mac's renderer still fails 24 of the 31 recorded scenes; the Android half of
`cargo xtask mobile` (no NDK here). No new string, so the six catalogues are unchanged. Next: SL-J11.8's
deep-link pairing payload (host, port, fingerprint, one-time code), or phase 7 if the owner opts in.

**Progress (2026-12-06, the computer hands its pairing over as one link).** SL-J11.8's pairing-link
rung. A desktop's address, its pinned certificate and its one-time code are three things a person
reads off one screen and types into another; `sortlens_remote::link` now carries them as
`sortlens://pair?host=…&port=…&code=…&fingerprint=…`. The grammar is exact: the scheme and the `pair`
authority are the only ones, each field appears once, unknown fields and fragments are refused, the
host must be a hostname or IPv4 literal a phone could dial (never `0.0.0.0`, never a path), the port is
1–65535 and the code exactly six digits; the fingerprint is the wire's own `Pin::parse`, normalized to
`sha256:…`. A link that names another computer and carries no fingerprint is refused rather than
filled in, because the form spends a pairing code over a wire nothing proved — the plaintext-LAN rule
applied to the one handoff that carries a credential. `sortlens-server` prints `pairing-link …` under
`pairing …`, and reprints it when the code expires: a loopback start names `127.0.0.1`, a LAN start the
address the machine would leave by (a UDP route lookup that sends nothing, to TEST-NET-1), and a
`--allow-plaintext-lan` start prints no link at all. On the phone, `apps/sortlens-mobile/src/pairlink.rs`
remembers the opened URL and wakes a frame; the scene delegate in `ios/main.m` forwards both a cold
start's `connectionOptions.URLContexts` and a later `openURLContexts`; the bundle declares the
`sortlens` scheme (`xtask/src/ios.rs`, pinned by a test); and the frame after a link fills address,
port, fingerprint and code and opens the connect page. The door is read once and a later open wins; a
link never pairs on its own — Test and Pair are still the person's taps — and a phone that already has
a computer is not re-pointed by one (forgetting it stays a Settings button). Three new strings in all
six catalogues (filled, already paired, refused with `{reason}`). Fail-then-pass: the four
`sortlens-remote` link tests were written before the type existed; the tree without `PairingLink` is
red with `E0433` (12 errors), and
`a_pairing_link_round_trips_the_address_the_pin_and_the_code`,
`a_link_without_a_fingerprint_is_only_for_this_machine`,
`what_is_not_exactly_a_pairing_link_is_refused` and
`a_port_or_a_code_the_wire_could_not_use_is_refused` pass with it. Also new: `sortlens-server`'s
`a_start_prints_a_link_the_phone_reads_back` (the printed line round-trips; a plaintext LAN start prints
none), `sortlens-mobile`'s `a_link_is_read_once_and_the_last_open_wins`,
`a_link_fills_the_form_and_spends_nothing` and `a_paired_phone_is_not_repointed_by_a_link`, and
`xtask`'s `the_bundle_claims_the_pairing_link_scheme`. Files: `crates/remote/src/{link,lib}.rs`,
`apps/sortlens-server/src/main.rs`, `apps/sortlens-mobile/src/{pairlink,entry,lib}.rs`,
`apps/sortlens-mobile/ios/main.m`, `xtask/src/ios.rs`, the six catalogues, this section,
`docs/ROADMAP.md`, `CHECKPOINT.md`. Gates: `cargo fmt --all -- --check` clean; clippy on
`sortlens-remote`, `sortlens-server`, `sortlens-mobile` and `xtask` with `--all-targets -- -D warnings`
(exit 0); `cargo test -p sortlens-mobile --lib` (167 passed), `cargo test -p sortlens-remote` (71
passed), `cargo test -p sortlens-server` (9 unit and 24 integration passed); `cargo xtask ci` (exit 0,
including `layers`, `docs`, `a11y` and `workflows`); `cargo xtask snapshot` (exit 0, five goldens
unchanged); `cargo xtask mobile ios` (exit 0); `cargo xtask ios sim` (exit 0) rebuilt and installed the
simulator bundle, whose `Info.plist` now declares the scheme, and `simctl openurl` resolves a link to
Sortlens (iOS offers `Open in “Sortlens”?`); the tap itself was not automated on this headless simulator, so
the fill was not observed on the device. Not run: `cargo xtask screenshots` — no recorded scene opens a
pairing form from a URL and this Mac's renderer still fails 24 of the 31 scenes; the Android half of
`cargo xtask mobile` (no NDK here). Not in this rung: Android's intent filter, so Android cannot open
the link yet; the QR and the link on the desktop's Sync & devices screen. Next: those, then revocation
UI, a VPN guide, plaintext refusal off loopback and Android Keystore parity.

**Progress (2026-12-06, a plain link is refused off this machine).** SL-J11.8's plaintext-refusal
rung. `crates/remote/src/client.rs`'s `Wire::new` now answers a `Result`: a held fingerprint still
makes pinned TLS, and a wire with none is allowed only where `is_local_host` says the address is this
machine — a loopback IPv4 or IPv6 literal, or `localhost`. Anywhere else the refusal is
`ClientError::Plaintext { host }`, whose sentence names the computer and says to pin its fingerprint;
nothing is written to the socket first, so no pairing code and no bearer token can leave in the clear.
`crates/remote/src/link.rs`'s loopback rule is that same predicate, so a pairing link and the wire it
fills cannot disagree about what "this machine" means. On the phone,
`apps/sortlens-mobile/src/send.rs` builds every worker's wire through one `link_wire` — pairing, the
connection test, the page, the snapshot, a thumbnail, a preview, an annotation, a collection and a
staged cull — and `crates/remote/src/send.rs`'s send run reports the refusal as its error before
reading a file. A person who types another computer's address without its fingerprint now hears why,
and the code is still theirs to spend.
Fail-then-pass: `sortlens-remote`'s `a_plain_link_off_this_machine_is_refused` was written before
the type answered `Result`; the tree without it is red with `E0599` (no `ClientError::Plaintext`, no
`is_err`/`is_ok` on `Wire`, seven errors) and green with the refusal naming `192.168.1.20`, a name
and `0.0.0.0` refused, `127.0.0.1`, `127.10.0.2`, `[::1]` and `LOCALHOST` still plain, and a pinned
wire still TLS. New with the rule, and green with it: `sortlens-mobile`'s
`a_pairing_to_another_computer_without_a_fingerprint_is_refused` (the attempt answers the refusal and
no token, address or paired state is stored) and the remote `send` module's existing tests. Files:
`crates/remote/src/{client,link,send}.rs`, `apps/sortlens-mobile/src/send.rs`, this section,
`docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: `cargo fmt --all -- --check` clean; clippy on
`sortlens-remote` and `sortlens-mobile` with `--all-targets -- -D warnings` (exit 0);
`cargo test -p sortlens-remote` (72 passed) and `cargo test -p sortlens-mobile --lib` (168 passed);
`cargo xtask ci`; `cargo xtask snapshot`; `cargo xtask mobile ios`. Not run:
`cargo xtask screenshots` — nothing paints differently, and this Mac's renderer still fails 24 of the
31 recorded scenes; the Android half of `cargo xtask mobile` (no NDK here). No new interface string,
so the six catalogues are unchanged: the refusal travels as a `ClientError` sentence like the
identity and connection ones. Next: SL-J11.8's remaining rungs — the revocation UI, the VPN guide,
Android Keystore parity or an honest note, and Android's intent filter and a QR — then SL-J11.9.

**Progress (2026-12-06, a phone hands its pairing back before it forgets it).** SL-J11.8's
revocation rung. "Forget this desktop" was local-only: the phone dropped its token while the
desktop's store kept the row, so a lost phone left a live credential behind. `POST /revoke` is
the API's one route outside the allow-list — it asks for no library command — and the bearer
names exactly the row to remove, so a device can hand back only its own token; no bearer and an
unknown token are both 401 before the store is asked, and a store that cannot write is 500.
`sortlens_remote::client` gains `revoke_request`/`revoke_answer` and `Client::revoke`, which
drops its copy of the token only after a 200 that says `revoked`; a refusal keeps it. The phone's
Send section paints `Revoke on the desktop` beside Forget, disabled while a send or another
revoke runs; the host asks on its own thread and forgets the pairing, saves the settings and
says the pair is gone only after the desktop answers success. A refusal or an unreachable
desktop leaves the pairing in place and puts the reason in a notice, because the token the
desktop still holds is still valid there. Eight new strings, rows in all six catalogues.
Fail-then-pass: the two `sortlens-remote` tests and the two phone tests were written before
`revoke`/`poll_revoke` existed, so the tree without them cannot compile them (`E0599` for
`Client::revoke`, `DesktopLink::revoking` and `Action::SendRevoke`); `sortlens-server`'s
`a_paired_phone_revokes_its_own_token` names a route the old handler answered with 404. Green:
the client's request is a bearer `POST /revoke` with an empty body and a 200 clears the token,
a 401 keeps it; the loopback test revokes, reads a 401 afterwards, is refused twice more without
a success, and finds the row gone from `remote-tokens.json`; the phone's worker sends
`Authorization: Bearer tok-9` and keeps its token until the host forgets, and a 401 answers the
desktop's reason; the shell test taps the new row and sees `Action::SendRevoke`.
Gates: `cargo xtask ci` green (fmt, workspace clippy `-D warnings`, 1,476 tests, layers,
roots, assets, fonts, version, attribution, a11y, docs, templates, workflows); the touched crates
alone hold 74 + 34 + 170 + 426 tests, no failures; `cargo xtask snapshot` 5 passed and unchanged;
`cargo xtask mobile ios` builds. `cargo xtask screenshots` still fails on this Mac's renderer (24

**Progress (2026-12-06, how the phone reaches a computer that is not its own machine is written
down).** SL-J11.8's guide rung and the honest note its Android half allows. The remote protocol
was already there — the pinned identity, the printed `sortlens://pair` link, the scoped token, the
retry schedule — but the two things a person actually has to decide (which network, and whether
the wire is proved) lived only in a `--help` text and a deployment line. `docs/REMOTE.md` now
holds the guide: the two supported shapes (one LAN, or a VPN/overlay the owner already runs, so
the reach is what that network gives and never "from anywhere"), the `--bind lan` start and its
printed fingerprint, opening the link on an iPhone, the fact that filling is not pairing, Test
before Pair, what the chip's three words mean and the 5 s–60 s retry, how a refused fingerprint
is refused before the code leaves, revocation from the phone and from the computer, and what
must never be opened (no port forwarding, no relay, no plaintext link off this machine). It also
states the limit this build still has: Android keeps its token in a `0600` file beside the
catalogue, not the Keystore (M8), and cannot open a link until its intent filter exists.
`xtask`'s `docs` gate now reads the guide and fails when it stops naming `sortlens://pair`,
`--bind lan` or `--allow-plaintext-lan` — a renamed flag or a moved safety rule cannot leave the
guide telling a person to do something that no longer works. `docs/UX.md` points at it, and
`docs/USER_TESTING.md` gains UT-J12 (the same walk) while UT-J11's stale "planned, not painted"
note is replaced with what is actually true.
Fail-then-pass: the gate check was written before the file existed and `cargo xtask docs` was red
with `docs/REMOTE.md: No such file or directory (os error 2)`; with the guide and README row it is
green (`xtask docs: ok`). Files: `docs/REMOTE.md`, `README.md`, `docs/UX.md`,
`docs/USER_TESTING.md`, `xtask/src/main.rs`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`.
Gates: `cargo fmt --all -- --check` clean; clippy on `xtask` with `--all-targets -- -D warnings`
(exit 0); `cargo xtask ci` (exit 0, including `layers`, `docs`, `a11y` and `workflows`);
`cargo xtask snapshot` (exit 0, five goldens unchanged). Not run: `cargo xtask screenshots` —
nothing paints; the Android half of `cargo xtask mobile` (no NDK here). No new interface string,
so the six catalogues are unchanged. Next: SL-J11.8's remaining rungs — a QR code and Android's
intent filter, then Keystore parity — then SL-J11.9.

**Progress (2026-12-06, the pairing line is painted as a QR a camera can open).** SL-J11.8's QR rung:
the link was a line to type or open, and a camera had nothing to read. `crates/remote/src/qr.rs`'s
`PairingQr::of_link` encodes the exact `sortlens://pair` string with `qrcodegen` at medium error
correction and composes the specification's four-module quiet zone around it; `dark(x, y)` reads the
symbol and the border as one grid, and `terminal_lines` paints two module rows per character cell
(`█`, `▀`, `▄`, space) under an explicit black-on-white colour pair, so a dark terminal theme cannot
invert the code and a terminal font taller than it is wide still gets square modules. The server prints
the block under `pairing-link` at start and when the code rotates, but only when stdout is a terminal:
a redirected start keeps the parseable line and writes no escape codes, and a link that no symbol can
hold keeps its line rather than half a picture. `docs/REMOTE.md` says a scanned link fills the same form,
so filling is still not pairing, and Android still cannot open a link until its intent filter exists.

Fail-then-pass: red first against the previous build — `crates/remote` did not compile (E0432/E0425 for
`PairingQr`, `DARK_ON_WHITE` and `RESET`) and `sortlens-server` did not compile (E0432 for
`pairing_lines`). With the module and the print block:
`a_pairing_link_becomes_a_qr_a_camera_can_locate` (the light quiet zone, the three finder rings, both
timing runs, determinism, a changed code changing the picture, and a payload no symbol holds refused),
`the_terminal_paints_black_on_white_square_cells` and `a_terminal_start_paints_the_pairing_link_as_a_qr`
pass. `qrcodegen` is MIT, dependency-free and attributed in `docs/ATTRIBUTION.md`. Files:
`crates/remote/src/{qr,lib}.rs`, `crates/remote/Cargo.toml`, `Cargo.lock`,
`apps/sortlens-server/src/main.rs`, `docs/REMOTE.md`, `docs/ATTRIBUTION.md`, `docs/USER_TESTING.md`,
this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: `cargo fmt --all -- --check` clean; clippy
on `sortlens-remote` and `sortlens-server` with `--all-targets -- -D warnings` (exit 0); `cargo test -p
sortlens-remote --lib` (76 passed) and `cargo test -p sortlens-server` (its unit, loopback and TLS
suites, 35 passed); the full `cargo xtask ci` (exit 0, its `docs`, `layers`, `attribution` and `a11y`
gates included) and `cargo xtask snapshot` (exit 0, five goldens unchanged). Not run:
`cargo xtask screenshots` — nothing paints in the shell and the known renderer gap stands; the Android
half of `cargo xtask mobile` (no NDK here). No new interface string, so the six catalogues are
unchanged. Next: Android's intent filter and Keystore parity, then SL-J11.9's sweep.

**Progress (2026-12-06, a mirror that landed is read again on its own clock).** SL-J11.4's last open half
was the refresh: a launch and a switch were the only two snapshot reads, so a phone left open on the
computer's library painted the catalogue it opened with however long it stayed, until the person
relaunched or switched sources and back. `apps/sortlens-mobile/src/mirror.rs` gains `Refresh`: a read
that lands schedules the next one `Refresh::EVERY` (five minutes) later, a due ask is consumed once so
no frame starts two, and a source that stops reading the computer — no pairing, or a mode that reads
only this phone — clears the schedule. `poll_link` starts the read when it is due and the reconnect
has nothing pending, so a refused read's growing wait still owns the clock, and it asks the frame clock
for that moment rather than repainting every frame. The mirror is still replaced by a whole snapshot,
because the wire has no change feed; the interval is minutes for that reason, and the delta stays named
as the wire's missing half.

Fail-then-pass: `apps/sortlens-mobile/src/mirror.rs`'s
`a_mirror_that_landed_is_asked_for_again_on_its_own_clock` was written before `Refresh` existed and is
red on the tree without it (`E0432`: no `Refresh`, no `Refresh::EVERY`); it is green with the first
interval, the ask consumed once, the next one scheduled by each landed read, and a stopped source
scheduling nothing. Files: `apps/sortlens-mobile/src/{mirror,lib}.rs`, this section and
`docs/ROADMAP.md`. Gates: `cargo fmt --all -- --check` clean; clippy on `sortlens-mobile` with
`--all-targets -- -D warnings` (exit 0); `cargo test -p sortlens-mobile --lib` (171 passed);
`cargo xtask ci` (exit 0, `layers`, `docs`, `a11y` and `workflows` included); `cargo xtask
snapshot` (5 passed, every published output unchanged); `cargo xtask mobile ios` (exit 0). Not run:
`cargo xtask screenshots` — nothing paints differently; the Android half of `cargo xtask mobile` (no NDK
here). No new interface string, so the six catalogues are unchanged. Next: the delta itself (a change
feed on the server) or SL-J11.8's Android rungs (blocked here: no NDK), then SL-J11.9's sweep.

**Progress (2026-12-06, a keyword rename on the computer's library is the computer's write).** SL-J11.5's
write path still left the keyword vocabulary out: with the Server source open, the editor's Rename and the
context menu's Delete Keyword ran against the mirror's engine, so the computer kept the old word while the
copy held a local change — the same class as the collection edit fixed on 2026-12-05, and the next sync
would refuse to replace the copy. The shell now routes both taps by `library_active`: the computer's
library pushes `Action::RenameTagRemote(from, to)` or `Action::DeleteTagRemote(tag)` and writes nothing,
while this phone's library keeps `engine.rename_tag`/`engine.delete_tag` and their notices. The host's
`DesktopLink` carries each ask on its own `sortlens-tag` worker as the wire's `tag.rename`
(`{"from","to"}`) or `tag.delete` (`{"tag"}`), words a connection or address failure as a refusal with the
desktop's sentence (a vocabulary write is one-shot and is not held in `pending.rs`), answers a 409 the same
way, and the frame loop reads the answer, says “Renamed #{tag} on the computer” or “#{tag} was deleted on
the computer”, and re-reads the mirror so the vocabulary it paints is the computer's. A filter naming the
old word is dropped at once, as the local path already did.

Fail-then-pass: `crates/ui/src/shell.rs`'s
`the_computers_library_changes_a_keyword_on_the_computer_not_on_its_copy` was written before
`rename_keyword` and the two actions existed and was red as a compile failure until they did (`E0425`/
`E0599`: no helper, no `RenameTagRemote`/`DeleteTagRemote`); it is green with the routing, the untouched
copy and the local engine path; the desktop host's exhaustive match over `Action` grew the two
no-op arms (it never opens a copy). `apps/sortlens-mobile/src/send.rs`'s
`a_keyword_rename_and_delete_go_out_as_tag_writes` was red for the missing `TagWrite`, `rename_tag`,
`delete_tag` and `poll_tag_write`; it is green with one `tag.rename` and one `tag.delete` at a fake
desktop, `Stored` both, and an unpaired link refusing with the pairing sentence. Files:
`crates/ui/src/shell.rs`, `apps/sortlens-mobile/src/{send,lib}.rs`, `apps/sortlens/src/main.rs`, three rows added to each of the six
`crates/ui/src/i18n/*.tsv` catalogues, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates:
`cargo fmt --all -- --check` clean; clippy on `sortlens-ui` and `sortlens-mobile` with `--all-targets
-- -D warnings` (exit 0); `cargo test -p sortlens-ui --lib` (427 passed) and `cargo test -p sortlens-mobile
--lib` (172 passed); `cargo xtask ci`, `cargo xtask snapshot` and `cargo xtask mobile ios` as reported in
CHECKPOINT.md. Not run: `cargo xtask screenshots` — no scene paints differently; the Android half of
`cargo xtask mobile` (no NDK here). Next: SL-J11.9's verification sweep; SL-J11.3's screenshot baseline
still waits on a renderer this Mac does not have, and SL-J11.7 on an original-bytes route.

**Progress (2026-12-06, the computer's library takes none of this phone's photographs).** SL-J11.3 closed
the limit the phase-2 note recorded. While `library_active == LibraryChoice::Server`, an empty copy paints
“This is the computer’s library” with “Add photos on the computer; they arrive here on the next sync.”
instead of the first-run card whose one button scanned this phone's folders into the copy (a scan writes
the rows the next sync must refuse to replace); the sidebar's add-folder glyph is painted only on this
phone's own library; `PaletteCommand::AddFolder` returns that sentence instead of pushing
`Action::PickFolder`, `PaletteCommand::Rescan` and the two keymap chords (`library.addFolder`,
`library.rescan`) refuse in the same words, and `phone_backup_page` paints “Its backups are made on the
computer.” with no “Back up library…”, “Restore into a folder…” or rollback row. The host is the floor
under a page the shell does not paint: `phone_only_refusal(active, &action)` refuses `PickFolder`,
`Rescan`, `RemoveRoot`, `Backup`, `BackupNow`, `RestoreBackup`, `RestoreBackupNow` and
`ReopenRollbackLibrary` with that sentence or the backup one, and `App::apply` notices it before anything
runs, while sending and the rest of the shell pass through.

Fail-then-pass: `crates/ui/src/shell.rs`'s
`the_computers_empty_library_offers_no_photo_import_from_this_phone` was red first (`assertion left ==
right failed … left: 0, right: 1`, the copy's title absent) and is green with the card, the hidden glyph,
the refused palette row and the backup page's sentence, then Phone active restores “Add photos”. The
host's `a_phone_only_action_is_refused_while_the_computers_library_is_open` (added with the guard) pins
the same refusal for the eight actions on the computer's library, accepts every one on this phone's own,
and keeps sending unrefused. Files: `crates/ui/src/shell.rs`, `apps/sortlens-mobile/src/lib.rs`, three
rows added to each of the six `crates/ui/src/i18n/*.tsv` catalogues, this section, `docs/ROADMAP.md` and
`CHECKPOINT.md`. Gates: `cargo fmt --all -- --check` clean; clippy on `sortlens-ui` and
`sortlens-mobile` with `--all-targets -- -D warnings` (exit 0); `cargo test -p sortlens-ui --lib` (428
passed) and `cargo test -p sortlens-mobile --lib` (173 passed); `cargo xtask ci`, `cargo xtask snapshot`
(five goldens unchanged) and `cargo xtask mobile ios` as reported in CHECKPOINT.md. Not run: `cargo xtask
screenshots` — this Mac's renderer gap stands, so no new frame could be checked; the Android half of
`cargo xtask mobile` (no NDK here). No `SL-J11.x` row is ticked: SL-J11.3's code is now complete but its
screenshot baseline still waits on that renderer. Next: SL-J11.9's verification sweep; SL-J11.7 on an
original-bytes route.

**Progress (2026-12-06, the sweep retires the sentence that made the phone its own only library).**
SL-J11.9's first rung, the stale-phrase search the row names. Two documents still described a shell that
could only read this phone: `docs/MOBILE_PLAN.md`'s evidence bullet said "the phone does not yet expose a
remote-server library browser" and kept the line true "until those phases land", and
`docs/ARCHITECTURE.md`'s phones line said "no network at runtime". Both are false since SL-J11.3's
onboarding and switcher and SL-J11.4's mirror: the shell opens whichever catalog the source names, and a
phone left on the computer's copy re-reads it on launch, on a switch and then every five minutes over the
pinned, paired wire. The evidence bullet now says what the code does and points at this section for what
the sources still do not do; the architecture line says the phone's only network is that paired wire, with
no third-party service and no account. `cargo xtask docs` gains `retired_library_claims`: it folds
whitespace and case, fails when either retired sentence comes back, and fails when the plan stops saying
the shell reads either library, so a later edit cannot quietly undo the sweep. Fail-then-pass: with the
gate in place and before the two edits, `cargo xtask docs` exited 1 with exactly
"docs/MOBILE_PLAN.md still says the phone does not expose the computer's library, which SL-J11.3 and
SL-J11.4 shipped" and "docs/ARCHITECTURE.md still says the phone uses no network at run time, which the
paired mirror makes untrue"; after the edits it prints `xtask docs: ok`. `xtask`'s
`the_sweep_reports_a_restored_phone_only_library_claim` pins the three facts: a restored claim is red, a
rewrite that drops the replacement is red, and the shipped wording passes. Files: `xtask/src/main.rs`,
`docs/MOBILE_PLAN.md`, `docs/ARCHITECTURE.md`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`.
Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p xtask --all-targets -- -D warnings`
(exit 0); `cargo test -p xtask the_sweep_reports_a_restored_phone_only_library_claim` (1 passed);
`cargo xtask ci` (exit 0); `cargo xtask snapshot` (exit 0, five goldens unchanged). Not run: `cargo xtask
mobile` — no phone-facing crate changed; `cargo xtask screenshots` — nothing paints and this Mac's
renderer gap stands. No new interface string, so the six catalogues are unchanged. Next: the rest of
SL-J11.9 — a fresh-toolchain and device probe and the honestly recorded walk — with SL-J11.3's
screenshot baseline still on the renderer, SL-J11.7 on an original-bytes route and SL-J11.8's Android
rungs on the NDK.

**Progress (2026-12-06, the computer's receipt comes back to the phone with its own undo).** SL-J11.5's
last named item: the undo receipt for a batch applied on the computer's library. The phone used to say only
"Applied {n} photo(s) on the computer" and could not name the batch in the computer's bin, so the way back
was out of reach. `photo.delete` now answers `"batch"`, the id `apply_candidates` just filed — the receipt
is fresh at that point, so the answer names this call's batch and no other row of `library.deleted`. The
link's `StagedCull` carries it, and `restore_cull`/`poll_restored_cull` send the computer's own
`library.restoreBatch` with that id over the same paired, pinned wire and the delete scope the batch was
applied under; no new permission or allow-list row. The shell's `RemoteReceipt` (`batch`, `mode`,
`applied`, `failed`) paints as a phone page: the applied count, where the files went (the tag line, a move's
folder, or the computer's Trash), and `Put them back` only when the bin can put the batch back — a tag or
move batch with nothing failed. A batch in the computer's Trash says so and offers only Done, because only
that Trash can put its files back. A restore re-reads the mirror, because the flags it restored came back
on the computer. The CLI's published `photo.delete` answer gains the additive `batch` field, so its schema
note and two goldens were refreshed deliberately.

Fail-then-pass: `crates/engine/src/lib.rs`'s `a_delete_answers_the_batch_it_filed` was red first
(`assertion left == right failed … left: Null, right: Number(1)`, the answer `{"applied":1,"failed":0,"rev":3}`)
and is green with the field; the same test then restores through the answered id and sees the bin empty.
`send.rs`'s `the_batch_a_cull_filed_comes_back_with_the_way_to_undo_it` and the shell's
`the_batch_the_computer_applied_offers_the_way_back_on_the_phone` were written before their types and page
existed, so their first compiled state is the missing symbols rather than a captured assertion; they now pin
the wire (delete, then `library.restoreBatch` with `{"id":9}`) and the page (the tag line with
`Action::RestoreRemoteBatch(9)`, the Trash line with no put-back). Files:
`crates/engine/src/lib.rs`, `apps/sortlens-mobile/src/send.rs`, `apps/sortlens-mobile/src/lib.rs`,
`crates/ui/src/shell.rs`, four rows in each of the six `crates/ui/src/i18n/*.tsv` catalogues,
`apps/sortlens-cli/src/main.rs` with `apps/sortlens-cli/tests/golden/49 schemas.txt` and
`52 delete as JSON.txt`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: `cargo fmt --all`
clean; `cargo clippy -p sortlens-engine -p sortlens-ui -p sortlens-mobile --all-targets -- -D warnings`
(exit 0); `cargo test -p sortlens-ui --lib` (429 passed) and `cargo test -p sortlens-mobile --lib` (174
passed); `cargo xtask ci` (exit 0); `cargo xtask snapshot` (5 passed, goldens unchanged after the reviewed
update); `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` — this Mac's renderer gap
stands; the Android half of `cargo xtask mobile` — no NDK here. SL-J11.5 was already ticked, so no ROADMAP
row changes. Next: the rest of SL-J11.9 — a fresh-toolchain and device probe and the honestly recorded walk —
with SL-J11.3's screenshot baseline still on the renderer, SL-J11.7 on an original-bytes route and
SL-J11.8's Android rungs on the NDK.

**Progress (2026-12-06, the probe says which half of the phone walk this machine can run).** SL-J11.9's
fresh-toolchain and device probe: `cargo xtask probe` reports the facts a walk is recorded against
instead of the walk asserting them. `xtask`'s `Pin::parse` reads the `[toolchain]` table of
`rust-toolchain.toml` (a wrapped array is one list), `installed_targets` and `installed_components`
read the sysroot's `lib/rustlib/<target>` folders and `bin` (`clippy` ships as `clippy-driver`),
`resolve_ndk` is now the one NDK lookup `mobile` also uses, so a probe and a build cannot disagree
about which NDK is in hand, `xcode-select -p` names Xcode, and `xcrun simctl list devices booted` is
counted and never named. Every path under the home folder prints `~`, because a probe line describes
a machine, not a person's directory. The phone environment is reported, never failed — no NDK is this
Mac's truth — while a pinned channel, target or component that is missing fails, because then a
gate's result would not mean what the walk says it means. The command is deliberately outside `ci`:
the answer is the machine's.

On this Mac (`cargo xtask probe`, 2026-12-06): toolchain `1.98.0` pinned and installed; both pinned
targets (`aarch64-apple-ios`, `aarch64-linux-android`); `rustfmt` and `clippy` installed; no NDK
(`ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT` and `$ANDROID_HOME/ndk` name none, so `cargo xtask mobile
android` cannot run here); Xcode at `/Applications/Xcode.app/Contents/Developer` with one booted
simulator, so `cargo xtask mobile ios` can run and an on-simulator walk is possible; verdict: the iOS
half can run here, the Android half cannot. That is the half of SL-J11.9's record that was missing:
the walk itself (onboarding, connect, sync and switch on the booted simulator) is the next slice, and
this probe is what it will be recorded against.

Fail-then-pass: the five tests were written before `Probe`, `Pin` and `newest_ndk` existed and were red
as compile errors (`E0422`, `E0425` twice, `E0433`, six errors), and are green: the report names a Mac
that cannot run the Android half, a home path never leaves it, the pinned toolchain (not the missing
NDK) is what fails, the pin parses a wrapped list from the file the build reads, and the newest NDK
under an SDK is the one `mobile` builds with. Files: `xtask/src/main.rs`, `README.md`, this section,
`docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: `cargo fmt --all -- --check`, `cargo clippy -p xtask
--all-targets -- -D warnings`, `cargo test -p xtask` (96 passed), the full `cargo xtask ci` and
`cargo xtask snapshot`. Not run: `cargo xtask screenshots` (nothing paints) and `cargo xtask mobile`
(no phone-facing crate changed; and this machine has no NDK for the Android half, which the probe
says). Next: SL-J11.9's walk on the booted simulator, recorded from this probe's answer, then its
ROADMAP tick.

**Progress (2026-12-06, the sources walk runs on the booted simulator).** SL-J11.9's honestly recorded
walk: `scripts/maestro/phone-sources.yaml` drives a freshly installed phone through the whole passage —
the first-run `Where are your photos?`, `Connect your computer`, a `sortlens://pair` link filling host,
port and code, `Test connection`, `Pair`, `Done`, `Both`, the source chip switching the shell to the
computer's launch-synced mirror (a photograph from the computer's grid), and the chip switching back to
this phone's own library. The host, port, code and photograph are `SORTLENS_WALK_*` values passed at run
time, so the file commits no address, token or fixture name; the screenshots stay in Maestro's run folder.
Run it against a disposable `sortlens-server` on loopback with a fixture photograph in its library, after
erasing the app's `Library/Application Support/Sortlens/config.toml` (a fresh install has none).

The red runs were the harness finding its own assumptions, not a product defect: the connect page does not
paint Settings' "pairing link filled the form" note (the filled address, port and code are the evidence),
and the pinned code's ten-minute window can expire while the machine is prepared, so a fresh code belongs
to the setup. With the assertions corrected and the server restarted, the walk's 24 executable steps ran
green and the two conditional steps (the Photos permission alert and iOS's open confirmation) skipped
because this install had already granted both. Files: `scripts/maestro/phone-sources.yaml`, this section,
`docs/ROADMAP.md`, `README.md`, `CHECKPOINT.md`. Gates: `cargo xtask ci`, `cargo xtask snapshot`,
`cargo xtask docs` and `cargo xtask probe`. Not run: `cargo xtask screenshots` (this Mac's renderer gap
stands) and `cargo xtask mobile` (no crate changed, and this machine has no NDK for the Android half).
Next: SL-J11.9's row is ticked; the phases still open are SL-J11.3's screenshot baseline (renderer gap),
SL-J11.7 (an original-bytes route) and SL-J11.8's Android rungs (the NDK and a JNI layer).

**Progress (2026-12-06, a refresh that finds nothing new keeps the mirror).** SL-J11.4's delta, at the grain the
wire can carry without a change feed: `library.snapshot` takes `since` — the log sequence a caller holds — and
answers `{"unchanged": true, "seq": n}` while the computer is still that edition, so a five-minute refresh of a
quiet library costs one small answer instead of the whole catalogue. The phone asks with the sequence its copy was
taken at (`App::mirror_seq`, cleared by `save_link` so another pairing's sequence never names an edition this phone
has not seen); an unchanged answer moves only the retry and refresh clocks, so the open engine, the grid's rows, its
scroll and the viewer stay where the person left them, where every refresh used to rewrite the mirror and reopen the
engine under them. Files: `crates/engine/src/lib.rs`, `crates/remote/src/client.rs` (`SnapshotAnswer`,
`snapshot_answer`, `snapshot_since`), `apps/sortlens-mobile/src/send.rs` (`read_snapshot(Option<u64>)`),
`apps/sortlens-mobile/src/lib.rs`, `docs/ROADMAP.md`, this section, `CHECKPOINT.md`. Tests, red then green:
`a_snapshot_asked_for_what_it_already_sent_says_nothing_changed` (the engine's unchanged answer and the change that
makes the next ask full), `a_snapshot_asked_for_its_sequence_answers_unchanged_or_the_catalogue` (the client's
parse and the `since` it sends) and `a_refresh_asks_with_its_sequence_and_hears_that_nothing_changed` (the paired
wire, inside `sortlens-mobile`). Gates: `cargo clippy -p sortlens-engine -p sortlens-remote -p sortlens-mobile
--all-targets -- -D warnings` (exit 0), the three tests, `cargo xtask ci` (exit 0, docs included) and `cargo xtask
snapshot` (5 passed) and `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` (nothing new is
painted, and this Mac's renderer gap stands) and `cargo xtask mobile`'s Android half (no NDK here). Next: the remaining SL-J11 phases are unchanged — SL-J11.3's
screenshot baseline, SL-J11.7 (an original-bytes route and owner opt-in) and SL-J11.8's Android rungs (the NDK and a
JNI layer); a snapshot larger than one request wants still has no paging.

**Progress (2026-12-06, a snapshot larger than one answer arrives a page at a time).** SL-J11.4's paging, the
open item the previous note named. `library.snapshot` now takes `limit` and `offset`: a caller that names a
page size gets a window of the catalogue's photographs with the rest of the state repeated, `seq` in every
answer and `next` naming the following window (null on the last page); a caller that names none still gets the
whole state, so an older client reads a newer desktop and an older desktop's paged ask is read as the whole
catalogue. `Catalog::snapshot_page` takes the window in the catalogue's id order — two pages of one edition are
the same rows in the same order — and `Client::snapshot_pages` walks the pages, keeps the first page's other
state and refuses a walk whose pages carry two sequences rather than gluing two editions into a catalogue no
computer held. The phone's `DesktopLink::read_snapshot` asks `SNAPSHOT_PAGE` (256) photographs at a time on the
same worker, so a large library is still read off the frame thread. Red first:
`a_snapshot_can_be_asked_for_a_page_at_a_time` (the engine's `next`, `total` and same-`seq` pages),
`a_snapshot_can_be_read_a_page_at_a_time` and
`the_phone_reads_a_snapshot_larger_than_one_answer_page_by_page` were added before their APIs existed; the
client and phone tests did not compile against the tree without `Client::snapshot_pages`, and the engine's first
page carried no `total`. Green: five photographs at two a page walk three pages that reassemble to the whole
catalogue; three scripted pages reassemble to ids 1–5 with `limit`, `offset` and `since` on every request; a
page from another edition is refused; a desktop that does not know the arguments still answers whole; and the
phone's two-page fake desktop hands the host one snapshot while its second request carries `offset: 2`. Files:
`crates/catalog/src/store.rs`, `crates/engine/src/lib.rs`, `crates/remote/src/client.rs`,
`apps/sortlens-mobile/src/send.rs`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: reported in
`CHECKPOINT.md`; not run: `cargo xtask screenshots` (nothing new is painted, and this Mac's renderer gap
stands) and the Android half of `cargo xtask mobile` (no NDK here). Next: the phases still open are SL-J11.3's
screenshot baseline (renderer gap), SL-J11.7 (an original-bytes route and owner opt-in) and SL-J11.8's Android
rungs (the NDK and a JNI layer); a page still repeats the state's non-photograph half, which collections and the
undo history bound rather than the number of photographs.

**Progress (2026-12-06, the computer's photograph can be read as the file it is, not only as pixels).**
SL-J11.7's named prerequisite, the original-bytes route. A copy or move between sources needs the
file the computer holds, and the wire had only `/thumb/<id>/<edge>`, which stops at the detail tier;
`/upload/<id>` answers an upload's status, not its bytes. `GET /original/<photo-id>` now answers
under the paired token's `read` scope with the catalogued file's own bytes untouched, typed from the
row's own extension (`original_content_type`: JPEG, PNG, GIF, WebP, TIFF, HEIC, DNG, QuickTime, MP4,
and `application/octet-stream` for anything else); an id the catalogue does not hold and a file that no
longer reads are the same 404 a thumbnail read gives, a path that is not a number is a 400, and the
root route's list names the new path. The body is read into memory by the existing transport — one
file per request, no second protocol and no streaming claim. `crates/remote/src/client.rs` gains
`original_request`, `original_answer` and `Client::original`, so the phone and the CLI read the same
route the server serves rather than a second client. No string was added to any catalogue and no
painted frame moved.
Red first: `crates/remote`'s `an_original_request_carries_the_token_and_returns_the_file` and
`an_unpaired_original_refuses_and_a_json_refusal_names_the_server` did not compile against the tree
(E0599, no method `original` on `Client`), and the server's
`a_paired_device_reads_an_originals_bytes_over_the_wire` did not either. Green: the wire's answer is
byte-for-byte the fixture's file; the raw response names `Content-Type: image/jpeg`; photo 999 is
`no such photo`; a removed file is `could not be read`; and the scope test now also proves a token
without `read` is refused by `/original` (`Permission::Read` is the one door for both pixel routes).
Files: `apps/sortlens-server/src/api.rs`, `apps/sortlens-server/tests/client.rs`,
`crates/remote/src/client.rs`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates:
`cargo fmt --all -- --check` clean; `cargo clippy -p sortlens-remote -p sortlens-server --all-targets
-- -D warnings` (exit 0); `cargo test -p sortlens-remote --lib` (82), `cargo test -p sortlens-server`
(every suite green); the full `cargo xtask ci` (exit 0), `cargo xtask snapshot` (five published
outputs unchanged) and `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` — no
painted frame changed and this Mac's renderer gap stands. Not run: the Android half of `cargo xtask
mobile`, this machine having no NDK. Next: SL-J11.7's owner-facing half — the phone's copy between
sources, which reads this route into this phone's library and ingests it — then the optional merged
timeline behind its own opt-in. SL-J11.7's row stays unticked until that action exists.

**Progress (2026-12-06, the computer's run can come home as files this phone owns).** SL-J11.7's
owner-facing half. The read path put the computer's library in the same shell, and its run's
selection page now offers `Copy to this phone` while the computer's library is the one open.
`apps/sortlens-mobile/src/copy.rs` is the copy itself: `copy_all` asks the paired wire for each
row's `/original` bytes, writes them to a staging file inside the destination, hashes that file
with the scan's own `content_key`, and only then claims a name — the computer's own leaf, cleaned
of the characters a foreign folder cannot hold, with `-1`, `-2`… when a different photograph
already carries it. A file whose key already matches is `already_here` and is not written again,
and bytes that do not match the key the computer recorded are refused rather than stored.
`copy::ingest` opens this phone's catalog (the one not open while the computer's is) and scans the
folder, so the copies are the phone's own rows with the same keys. `DesktopLink::copy` runs the
whole thing on a worker over the same pinned door every route uses, `poll_copy` lands
`CopyAnswer { report, library_error }`, and the host says `Copied {n} photo(s) to this phone`,
`Those photos are already on this phone`, `Copied {copied} of {n} photo(s) to this phone` or
`The computer could not copy the photos: {error}`; a folder that landed but could not be read is
its own sentence, because the bytes are on the phone either way. Nine strings gained rows in all
six catalogues.
Red first: the copy module's five tests were written against stubs and failed with `not yet
implemented` before `copy_all`, `safe_name` and `ingest` existed; the wire test and the shell test
were added with the code they exercise. Green: the first copy writes the computer's bytes under
its name and the second asks the wire again yet writes nothing; two different files of one name
leave `holiday.jpg` and `holiday-1.jpg`; a name is a leaf a Windows folder can hold; bytes that
do not match the computer's key never land; two copied photographs are the phone's catalog's
rows; a fake `/original` desktop puts the file in this phone's library over the paired wire; and
the computer's run offers the row, the tap names exactly that run, and this phone's own run offers
no such row.
Files: `apps/sortlens-mobile/src/{copy,send,lib,places}.rs`, `apps/sortlens-mobile/Cargo.toml`,
`Cargo.lock`, `apps/sortlens/src/main.rs`, `crates/ui/src/shell.rs`, `crates/ui/src/i18n/*.tsv`
(six), this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: `cargo fmt --all -- --check`
clean (via `ci`); `cargo clippy -p sortlens-mobile -p sortlens-ui --all-targets -- -D warnings`
(exit 0); `cargo test -p sortlens-mobile copy` (7 passed) and `the_phone_copies` (1 passed);
`cargo test -p sortlens-ui the_computers_run_offers` (1 passed) and `every_painted_literal` (1
passed); full `cargo xtask ci` (exit 0), `cargo xtask snapshot` (5 passed, every published output
unchanged) and `cargo xtask mobile ios` (exit 0). Not run: `cargo xtask screenshots` (this Mac's
renderer gap stands) and the Android half of `cargo xtask mobile` (no NDK here). Next: SL-J11.7's
move (the computer's copy removed after the phone's ingest, under its own opt-in) and the optional
merged timeline behind its own opt-in; the row stays unticked until then.

**Progress (2026-12-06, the computer's run can move off the computer, one proved photo at a time).**
SL-J11.7's move. Beside `Copy to this phone`, the computer's run offers `Move to this phone`, and
that row is a question before it is anything else: `Move {n} photos off the computer?`,
`Their files go to the computer's Trash.` and `Only the photos whose bytes this phone verified are
removed.` — the run, the destination and the rule, with `Move` and `Cancel`. Only the answer
raises `Action::MoveToPhone(ids)`.
`copy::shift_all` is the order the move owes: `copy_all` first, and the computer is asked for a
removal only when the landing rows are non-empty, with exactly those ids — a row whose bytes did
not match its key, or whose name already held another photograph, stays where it is. `CopyReport`
grew `landed`, the ids whose bytes this phone can prove, and the copy now refuses a name collision
instead of suffixing it (a second `holiday.jpg` is `failed`, not `holiday-1.jpg`), so a removal
can never name a file this phone rewrote under a name the computer never gave it. The copy note's
older `holiday-1.jpg` sentence is superseded by this. `DesktopLink::move_photos` runs the copy on
the same worker and, only after the catalog read the folder, calls `photo.delete` with the landed
ids and `mode: "trash"`; `CopyAnswer` carries `removed: Option<Result<Removal, String>>`, and the
host says `Moved {n} photo(s) off the computer` (or `…, {n} failed`), `The computer removed none of
the photos; they are still on it`, or `Copied to this phone, but the computer did not remove them:
{reason}` — the bytes are here either way, and a cancelled run removes nothing. The desktop's own
build answers the action with nothing, as it does the copy. Ten strings gained rows in all six
catalogues.
Red first: the two `copy.rs` move tests were written before `shift_all`, `ShiftReport` and
`CopyReport.landed` existed, and the run that followed failed to compile them (`E0425` on exactly
those names, then `E0308` where the removal was a bare `Removal` before the wire's refusal became a
`Result`); the shell test was written before `Action::MoveToPhone` and `PhoneSelectionPage::Move`
existed, and the tree could not name them until the row, the question and the action were added.
Green: a move removes from the computer only the ids that landed, a mismatched-key row staying on
the computer; a move whose copy landed nothing asks the computer nothing, and a computer that will
not remove still leaves the copy here and is said as such; one name keeps one photograph and the
second answers rather than being suffixed; a fake desktop is asked for exactly one `photo.delete`
naming the landing id in the Trash mode, after its bytes landed here and this phone's catalog read
them, and the batch it files is the answer's; the computer's run asks `Move 2 photos off the
computer?` naming the Trash, the tap raises exactly `MoveToPhone(ids)`, and this phone's own run
offers no such row.
Files: `apps/sortlens-mobile/src/{copy,send,lib}.rs`, `apps/sortlens/src/main.rs`,
`crates/ui/src/shell.rs`, `crates/ui/src/i18n/*.tsv` (six), this section, `docs/ROADMAP.md` and
`CHECKPOINT.md`.
Gates: `cargo fmt --all -- --check` and `cargo clippy -p sortlens-ui -p sortlens-mobile
--all-targets -- -D warnings` clean; `cargo test -p sortlens-mobile --lib copy` 11 passed (both move
tests and the rewritten collision test among them) and `the_phones_move` 1 passed;
`cargo test -p sortlens-ui --lib the_computers_run_asks`, `every_painted_literal` and
`catalogs_load` 1 passed each; `cargo xtask ci` exit 0 (fmt, clippy, the workspace's tests, layers,
roots, assets, fonts, version, attribution, a11y, docs, templates, workflows), `cargo xtask
snapshot` exit 0 with `every_published_output_is_unchanged` 5 passed, and `cargo xtask mobile ios`
exit 0. Not run: `cargo xtask screenshots` (this Mac's renderer gap stands) and the Android half of
`cargo xtask mobile` (no NDK here: `aarch64-linux-android-clang` is missing).
Next: SL-J11.7's last piece, the optional merged timeline behind its own opt-in (a source badge and
identity by content hash), then SL-J11.8's connectivity hardening; the row stays unticked until
the timeline's opt-in exists.

**Progress (2026-12-07, a frame's keycaps are the ones its own stack and platform say).** SL-J11.3's
screenshot baseline was recorded as "this Mac's renderer": `cargo xtask screenshots` failed 25 of 31
scenes here, each diff a keycap-sized patch in the top bar. Both causes were the machine leaking into a
paint, not the rasteriser. First, `keymap::spell` asked the compile-time font table (`fonts::symbols()`)
while the harness installs egui's own stack, so a craft-fonts build spelled glyphs the frame's faces
could not draw; `fonts` now records the stack `install`/`install_builtin` put on the context
(`installed_symbols`), the keymap asks that record, and `spell_for` holds the pure rule. Second, the
search hint and the keymap's platform came from `Platform::current()`, so this Mac painted `⌘K`
against frames painted on CI's Linux keyboard; `keymap` gained `pin_reference_platform` (the harness's
call, beside `install_builtin`), `platform()` as the one answer a paint uses, and `build_for` for a named
platform. `set_frames` also stopped counting a run's own `<scene>.new.png`/`<scene>.diff.png` and
macOS's `._<scene>.png` companions as baselines, which failed the two-set comparison on a clean tree.
Red first: the keycap test did not name `spell_for`/`installed_symbols` (`E0425`); the screenshot gate
failed 25 of 31 scenes with `⌘K` against `Ctrl+K`; and the two-set comparison counted macOS's
`._settings-sync-*.png` companions as scenes, exactly as it had counted a red run's own artifacts.
Green: `cargo test -p sortlens-ui --lib keymap::tests` 16 passed (the four spellings, the installed-stack
rule, the pin and its release, and every catalog row among them); `cargo xtask screenshots` 26 passed,
5 failed where it was 6 passed and 25 failed — the 20 repaired frames are the keycap class, and the five
left are another slice's in-flight paint (the phone title and the settings scroll, whose diffs show the
words changing) plus the map tiles of `places`, not this change; `cargo xtask snapshot` 5 passed. `cargo
xtask ci`'s fmt and clippy steps are clean, but its workspace tests stop on three `shell::tests` of the
co-working slice's uncommitted source-chip and welcome card (436 of 439 pass), which is red without this
change too.
Files: `crates/ui/src/{fonts,keymap,shell}.rs`, `crates/ui/tests/screenshots.rs`, this section,
`docs/ROADMAP.md` and `CHECKPOINT.md`.
Next: paint the first-run question's own scene into both committed sets (a red CI run hands over the
`lavapipe` frame), then tick SL-J11.3; the row's code is complete.

**Progress (2026-12-07, the first run's question is a frame).** SL-J11.3's last named item, the first-run
question's own baseline. `the_source_question_paints_a_first_run_in_both_themes` paints it at 390×780 in
both committed themes: the question stands the shell down, so the frame is one page — the three setups,
the computer's closed row with `Connect your computer`, and `Set up later`. Red first, exactly as the
harness reports a scene that has no frame yet (`phone-source-question-charcoal: Missing snapshot`, and
the same for paper), green once the baselines exist.
The `lavapipe` set cannot be painted on this Mac, and `ci.yml` paints that set only on a pull request or
a push to `main`, which is why this scene waited: a branch gets no paint, and a push to `main` with one
set is red on the other. This tick adds `.github/workflows/screenshot-set.yml` — the same screenshots
job on `workflow_dispatch`, the same runner, packages and set — whose artifact is adopted with `cargo
xtask screenshots --adopt .ci-shots`. Its first dispatch uploaded the frames it had *matched* and none of
the ones it had painted, because a scene's frame is written beside its baseline at the top of
`lavapipe/` and the glob named only the nested folder; it now names both, and the frames of both themes
arrived. The second dispatch's artifact unpacked each frame beside its AppleDouble twin (`._name.png`),
and the adopt copied those too, so `adopted_baseline` now skips any name that starts with a dot — a test
holds it. With that, the scene lands in both sets in one commit and the next one added here does not have
to wait for a red `main` to be painted.
Files: `crates/ui/tests/screenshots.rs`, the four frames under `crates/ui/tests/snapshots/` and
`lavapipe/`, `.github/workflows/screenshot-set.yml`, `xtask/src/main.rs`, `Cargo.lock` (the `deny`
gate's advisory `RUSTSEC-2026-0649` wants `serde_json >= 1.0.157`; the lock moves 1.0.154 → 1.0.157,
no manifest changes), `docs/ROADMAP.md`, `CHECKPOINT.md` and this section.
Gates: `cargo fmt --all -- --check` clean; `cargo xtask layers`, `cargo xtask workflows` and `cargo xtask
snapshot` (five published outputs unchanged) ok; the scene's own test green under `--all-features`, as
is `every_scene_is_painted_in_both_committed_sets`; `cargo-deny check` green (advisories, bans,
licenses, sources) with the bumped lock — `xtask deny` here cannot load its own advisory database,
because every checkout on this exFAT volume unpacks AppleDouble twins the parser rejects, so the gate
ran against a clean `CARGO_HOME` instead. `cargo test -p xtask` (the two adopt tests among them) green.
Not run: `cargo xtask mobile` (no phone crate changed) and the Android target (no NDK). `cargo xtask
screenshots` and `cargo xtask ci` are red here on the co-working slice's uncommitted paint and tests
(`phone-*`, `settings-*`, `places-*` and three `shell::tests`), not on this row. **Next:** SL-J11.7's
merged timeline behind its own opt-in, the phase list's last open item; SL-J11.8's Android rungs stay
blocked (no NDK and no Android project in this tree).

**Progress (2026-12-07, the Android token store's limit is a checked note, not a promise).** SL-J11.8's
last open half is Android Keystore parity, and its row allows the honest note in place of it. The tree
cannot keep the promise yet and that is the decision, not a gap nobody looked at: `apps/sortlens-mobile`
has no Java or Kotlin layer at all (no manifest template, no JNI, and this Mac has no NDK), so the
phone's secure store opens the iOS Keychain on iOS and its private `0600` file everywhere else, Android
included. The note already said so in two places, which is exactly the kind of sentence a later edit
deletes while the code stays the same. `xtask`'s `docs` gate now reads it (`android_token_store`):
`docs/REMOTE.md` must keep saying Android keeps its token in a `0600` file beside its catalogue, and no
document may say the token is in the Android Keystore while it is not. Whitespace and punctuation are
folded, so a rewrapped line or a back-ticked `0600` is the same claim; a progress note that discusses
the wording cannot stand in for the guide's own sentence.

Fail-then-pass: `xtask`'s `the_android_token_store_note_cannot_be_lost_or_upgraded` was written first
and was red against the tree with `E0425` (no `android_token_store`); with the checker it is green for
the shipped wording, for a plan that stops recording the note, for a guide that drops it, and for a
guide that claims the Keystore. Breaking the real guide's sentence turns `cargo xtask docs` red with
"docs/REMOTE.md no longer says Android keeps its token in a 0600 file beside its catalogue, the limit
SL-J11.8 records instead of Keystore parity", and restoring it turns that complaint off.

Files: `xtask/src/main.rs`, this section, `docs/ROADMAP.md` and `CHECKPOINT.md`. Gates: `cargo fmt --all`
clean; `cargo clippy -p xtask --all-targets -- -D warnings` (exit 0); `cargo test -p xtask` (97 passed);
`cargo xtask docs` is green for this change and reports exactly one pre-existing problem that is not
this slice's — an untracked `docs/SL-J12_MEDIA_PERF.md` in the shared tree that no README row mentions.
Not run: `cargo xtask screenshots` (nothing paints) and the Android half of `cargo xtask mobile` (no NDK
here). No new interface string, so the six catalogues are unchanged. Next: SL-J11.9's closing sweep (the
latest ROADMAP milestone rows, the README status and the stale-phrase search against the whole tree),
since SL-J11.7's merged timeline stays the owner's opt-in and SL-J11.8's remaining rung needs an Android
host project this machine cannot build.

**Progress (2026-12-07, main's red shell test waits for the panel instead of trusting the clock).** No
SL-J11 phase advanced: CI on `main` was red at `ce2bb08` (run `47793541137`, one job reported, `ci
(ubuntu-latest)`), and repairing that is the slice by the loop's own contract. The failing test is
`shell::tests::the_suggestions_tab_accepts_and_dismisses_for_the_whole_selection`, which panicked at
`crates/ui/src/shell.rs:43559` on "every row can be dismissed" with 438 of 439 tests passing. It is not a
product defect and it is not flaky in the sense of "rerun it": the undo before the dismissal is a catalog
write, so the answer the Suggestions panel holds no longer describes the library, the panel asks the
worker again, and the test painted three frames and then looked for the dismiss `×` while the row was
still a spinner. On this Mac the worker usually answers within those three frames; on CI's runner it does
not, so the test was a race that happened to be won here. The fix is to wait the way the test already
waits for the first pass: if the answers are not ready after the undo, ask and poll the engine (up to 600
5 ms steps, the same budget as the first wait), assert they are ready, and only then paint and click. The
first wait in the same test was already written this way; the second never had been.
Fail-then-pass: reproduced deterministically by slowing the `sortlens-suggest-many` worker in
`crates/engine/src/lib.rs` by 50 ms (a probe, removed before the commit), which produced CI's exact
failure at the same line; with the wait, the same slowed worker passes. Under the ordinary worker, `cargo
test -p sortlens-ui` is 439 passed, 0 failed.
Files: `crates/ui/src/shell.rs` (the test only; no product code and no string changed, so the six
catalogues are untouched), this section, `docs/ROADMAP.md`'s SL-J11.9 row and `CHECKPOINT.md`.
Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p sortlens-ui --all-targets -- -D warnings`
(exit 0); `cargo test -p sortlens-ui` (439); `cargo xtask ci` and `cargo xtask snapshot` recorded in
`CHECKPOINT.md` with the numbers they printed. Not run: `cargo xtask screenshots` (nothing paints) and
`cargo xtask mobile` (no phone-facing crate changed). **Next:** SL-J11.9's remaining closing sweep — the
late ROADMAP milestone rows, the README status paragraph and the stale-phrase search against the whole
tree — then SL-J11.7's merged timeline whenever the owner opts in.

**Progress (2026-12-07, the README's open list names what is left of the library source).** SL-J11's
remaining work is two genuinely blocked rows and one honest gap the sweep kept finding by hand. The stale
phrases are clean (a search over `*.md` for `no cloud`, `No account, no cloud`, `phone does not yet
expose a remote library` finds only the contract, this section's own phase text and dated notes quoting
the retired wording — no live claim). The two blocked rows then were SL-J11.7's merged timeline, behind
the owner's explicit opt-in, and SL-J11.8's Android intent filter and Keystore bridge, which need an
Android host project this tree does not have. Both have moved since: the merged timeline is an opt-in a
phone can turn on, and the intent filter landed 2026-12-07 as generated bundle metadata, which needs no
host project to state (only an APK does); the Keystore bridge still waits on one. What was actually wrong
was the README: its status paragraph calls **SL-J11** one of the two buildable rows that stay open, and
the "What is still open" list a reader scrolls to
described the phone app but never mentioned the source feature, so the open row had no explanation
anywhere a reader would look. `xtask`'s `readme_open_list_names_sources` now requires the list to name
both open rows (read as their `(code)` label, in that section only — a mention above the heading does not
count), and `cargo xtask docs` fails when one is dropped. The README entry names the merged timeline as the
owner's opt-in and Android's two rungs as blocked on a host project, and points at `docs/REMOTE.md` for the
token limit instead of restating a promise. Fail-then-pass:
`the_sweep_reports_an_open_list_that_forgets_the_sources_row` did not compile against the previous tree
(`E0425 cannot find function readme_open_list_names_sources`) and passes now; `cargo xtask docs` was red on
this root `README.md's "What is still open" does not name SL-J11` and is clean for it after the edit.
Files: `xtask/src/main.rs`, `README.md`, this section and `docs/ROADMAP.md`. Gates: `cargo fmt --all
-- --check` clean; `cargo clippy -p xtask --all-targets -- -D warnings` (exit 0); `cargo test -p xtask
--bin xtask` (98 passed). `cargo xtask ci` and `cargo xtask snapshot` recorded in `CHECKPOINT.md` with
the numbers they printed; `cargo xtask docs`'s one remaining problem is another loop's untracked
`docs/SL-J12_MEDIA_PERF.md`, not this slice. Not run: `cargo xtask screenshots` (nothing paints) and
`cargo xtask mobile` (no phone-facing crate changed). **Next:** SL-J11.7's merged timeline only when the
owner opts in, and SL-J11.8's Android rungs when an Android host project and an NDK exist; otherwise the
sweep is closed.

**Progress (2026-12-07, the merged timeline is a read of both libraries, and the shell stops racing its worker).**
SL-J11.7's merge is built: `sources::MergedTimeline` is a pure read of the active source's engine and the
other's, joined by `Photo.key` — the scan-time content key, so two files that are the same photo are one row
whatever path or name they arrived under. A row carries how many copies each library holds and which one is
shown (the phone's, when the phone has one), `at(source, key)` answers which `PhotoId` a surface would open in
a given library, photos with no key (`0`) are not rows, and the rows sort by key so the order is stable
across libraries and refreshes. It has no per-frame caller and no surface yet: opening it is the owner's
opt-in, which is still not recorded, so the row stays open. Fail-then-pass:
`sources::tests::the_merged_timeline_holds_both_libraries_by_content_key` did not compile against the
previous tree (`E0433 cannot find type MergedTimeline`) and passes now, reading one shared row out of a copy
and its original and still holding the phone's copy after the computer's file is removed and the engines
rescanned. Separately, main's CI was red at `e9adfb4` (run 47803056838) on
`shell::tests::the_ai_settings_section_gates_install_behind_consent`, which has passed for dozens of ticks
on this Mac: `ai_models_section` asked the store to verify and expected the rows on the *next* frame, and the
rows arrive from a spawned worker, so a runner whose spawn outruns that frame kept the section on `Checking
the models on disk…` for ever. The section now asks again on every frame and requests a repaint while it
waits, and `Engine::begin_model_verify` collects a running verification's answer into the cache when the
worker has one, so no frame paints rows it was not handed and no spinner outlives its answer. Fail-then-pass:
`shell::tests::the_ai_settings_section_waits_for_a_running_verification_rather_than_giving_up` fails against
the previous engine (`the held answer must not be handed over by the call`: the call delivered the running
worker's answer on the frame it was asked on) and passes now; the reproduction of the shipped delivery on top
of the new shell leaves it green, and the honest reading is that the shell half is not isolated by it — the
one-frame race is a thread spawn wide and neither a sweep nor a sleep lands inside it.
Files: `apps/sortlens-mobile/src/sources.rs`, `crates/engine/src/lib.rs`, `crates/ui/src/shell.rs`, this
section and `docs/ROADMAP.md`. Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p sortlens-engine
-p sortlens-ui --all-targets -- -D warnings` (exit 0); `cargo test -p sortlens-mobile` (203 passed); `cargo
xtask layers` ok; `cargo xtask snapshot` and `cargo xtask ci` recorded in `CHECKPOINT.md`. Not run: `cargo
xtask screenshots` (nothing paints) and `cargo xtask mobile` (no phone-capable crate's phone path changed
this tick — the mobile change is library code with no surface). **Next:** SL-J11.7's surface and badge still
wait on the owner's opt-in; SL-J11.8's Android rungs still wait on a host project and an NDK.

**Progress (2026-12-07, SL-J11.7's merged timeline has its opt-in and its page).** The merge is no longer a
read with no surface. Settings' library-source section offers `Show both libraries together` only in Both,
off until the owner asks, and writes `PhonePrefs.sources.merged` through its own switch —
`merged_timeline()` reads that answer through the same Both choice, so a file that later moves to one
library keeps the opt-in for Both's return and paints nothing meanwhile. `Open both libraries` asks the
host; `SourceManager::merged_cards` opens the catalog the shell is *not* reading for the length of one call
and drops it again, so the open library keeps its cursors and held edits, and a folder that cannot be read is
the page's sentence rather than an empty list. The page lists every photograph once, ordered by content key,
with the 8×8 hint of the copy it is shown from (registered straight from the row, so the list paints before
any decode), its name, and a badge that is `Both` when both libraries hold a copy and the owning library's
word otherwise. A row taps through: the host moves the shell to that library through the same
`switch_library` Settings uses when it is reading the other one, finds the photograph by content key, and
`pending_open` has the shell select it and open the viewer on the next frame. Fail-then-pass:
`sources::tests::the_merged_cards_carry_the_name_and_library_a_row_is_shown_from` (`E0599` no
`merged_cards`) and `prefs::tests::the_merged_timeline_is_an_opt_in_that_only_both_can_use` (`E0425` no
`remember_merged`) did not compile against the previous tree and pass now;
`shell::tests::the_merged_page_names_the_library_of_every_photograph_once` and
`shell::tests::the_merged_timeline_is_an_opt_in_beside_the_source_choice` failed on the missing fields and
actions and pass now. Files: `apps/sortlens-mobile/src/prefs.rs`, `apps/sortlens-mobile/src/sources.rs`,
`apps/sortlens-mobile/src/lib.rs`, `crates/ui/src/shell.rs`, the six `crates/ui/src/i18n/*.tsv`
catalogues, this section and `docs/ROADMAP.md`. Gates: `cargo clippy -p sortlens-ui -p sortlens-mobile
--all-targets -- -D warnings` (exit 0); `cargo test -p sortlens-mobile the_merged` (3 passed);
`cargo test -p sortlens-ui the_merged` (2 passed); the catalogue tests (`catalogs_load_and_routed_keys_have_rows`,
`every_painted_literal_in_the_shell_and_the_host_comes_from_the_catalogues`) pass with the nine new keys in
all six files. `cargo xtask ci`, `cargo xtask snapshot` and `cargo xtask screenshots` are recorded in
`CHECKPOINT.md`; the page is phone-only and no screenshot scene paints it, so no baseline moved. Not run:
`cargo xtask mobile` (this Mac has no Android NDK or Xcode project). **Next:** SL-J11's remaining work is
SL-J11.8's Android intent filter and Keystore bridge, still blocked on an Android host project; the sources
loop's other phases are done.

**Progress (2026-12-07, a phone that lost the computer says when it asks again).** SL-J11.8's reconnect
rung was built 2026-12-06 and its states were not painted: a refused read of the computer's catalogue
scheduled the next ask (five seconds doubling to a minute, reset by a read that lands) and
`poll_mirror_clock` honoured it, but Settings said `Last synced …` with nothing about the wait the host
was already keeping, and nothing in the frame could paint the moment it would try again. `UiState` gains
`library_retry: Option<Duration>`, written every frame by the host from `mirror::Reconnect::wait_from`
through `library_retry(wait, reads_server, paired, token)` — a local library, a forgotten pairing or a
link with no token is waiting on nothing, so a stale clock never paints a countdown on a shell that is
not on the wire; `None` while an ask is in flight and after one lands, which is exactly when the clock is
idle. `source_chip_label` is the one place the chip's words are built (the library, then `away · trying
again in {n} s` when a wait is scheduled, the copy's date or `not checked yet` otherwise, and the phone's
own library with no wire to report on), and Settings adds `The computer is away; trying again in {n} s`
above the copy's age. `retry_seconds` rounds the wait up and never below one, so a wait with a fraction of
a second left never reads as a retry that already happened and a sub-second wait never reads `in 0 s`; the
number goes through `i18n::count`. Fail-then-pass: `shell::tests::the_source_chip_dates_the_computers_copy`
was red on its new assertions (`the chip says when the next ask is`) and
`shell::tests::the_source_note_dates_the_computers_copy_once_it_has_synced` on `the wait to the next ask is
said`, both green after; `tests::the_phone_tells_the_shell_when_it_asks_the_computer_again` proves the
host's four answers and the words for the wait it hands over, and that a shell moved to its own library
paints none. Reading back found that the chip this file has called the source chip since SL-J11.4 is not
painted by any frame in `shell.rs`: `library_synced` reaches only Settings, and `LinkState` reaches only
that note, so the label is now a pure function the present can be asserted against and the header chip
stays the open gap SL-J11.4's own entry records. `apps/sortlens-mobile/src/send.rs` also pins the
discovery test against the port race that made `cargo xtask ci` red: the scan's port is held in a
SO_REUSEPORT group for the test's length, and ten parallel copies of the test now pass where three in ten
failed before. Files: `crates/ui/src/shell.rs`, `apps/sortlens-mobile/src/lib.rs`,
`apps/sortlens-mobile/src/send.rs`, the six `crates/ui/src/i18n/*.tsv` catalogues, this section and
`docs/ROADMAP.md`. Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p sortlens-ui -p
sortlens-mobile --all-targets -- -D warnings` recorded in `CHECKPOINT.md`; `cargo test -p sortlens-ui
the_source_` (4 passed); `cargo test -p sortlens-mobile --lib` (206 passed); `cargo xtask ci` and `cargo
xtask snapshot` recorded there. Not run: `cargo xtask screenshots` (no committed scene paints the chip) and
`cargo xtask mobile` (this Mac has no Android NDK). **Next:** paint the header chip its label describes,
then SL-J11.8's Android intent filter and Keystore bridge, still blocked on an Android host project.
**Progress (2026-12-07, the canvas header paints the chip its label describes).** SL-J11.4's open gap,
closed. The source chip existed until the previous tick's shell read-back deleted it along with its call
site; this tick paints it again, driven by the label the reconnect work built. `library_source_chip` sits on
a line of its own above the canvas title and only on a phone (`on_phone`: narrow and a reported bottom
inset) whose mode reads the computer (`reads_server`), so a phone-only setup and every desktop width paint
nothing and no existing frame moves. Its words are `source_chip_label`'s: `My computer · synced 3 min ago`
once the mirror has been written, `My computer · away · trying again in 9 s` while a refused read waits,
`not checked yet` before the first sync, and `This phone` alone while `Both` reads the phone's own library —
the phone is not a link, so a state word there was the computer's answer about a *different* library (the
first painted frame said `This phone · reachable`, found by the probe and pinned in
`the_source_chip_dates_the_computers_copy`). With `Both` the chip is the switch to the other library — one
`SetLibrarySource { mode: Both, active: other }`, the same action the bottom bar's source tab emits, so the
frame never moves a library itself — and with only the computer configured it opens Settings' Library source
section. It is one accessible `Button` whose name is `Library source: {label}. {action}`. `link_state_word`
and the two rows only it used (`reachable`, `not paired`) are gone: no frame can say them any more, and a
catalogue row nothing paints is a claim about the interface that is not true. No string is new, so the six
catalogues lose two rows each and gain none. Fail-then-pass:
`shell::tests::the_phones_canvas_header_paints_the_source_chip_and_switches_the_library` was red with the
call site removed (`one source chip names the open library: []`) and is green after it; the phone-label
assertion in `the_source_chip_dates_the_computers_copy` was red on `This phone · away` before the label
learned that the phone's own library has no state. Files: `crates/ui/src/shell.rs`, the six
`crates/ui/src/i18n/*.tsv` catalogues (two dead rows removed each), this section and `docs/ROADMAP.md`.
Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p sortlens-ui --all-targets -- -D warnings`;
`cargo test -p sortlens-ui source_chip` (3 passed, red then green); `cargo xtask ci` and `cargo xtask
snapshot`. Not run: `cargo xtask screenshots` (no committed scene configures the computer's library, so no
scene paints the chip; this Mac's renderer gap also stands) and `cargo xtask mobile` (no phone-facing crate
**Progress (2026-12-07, Android can open the pairing link, and a refused link costs a sentence).** SL-J11.8's
intent-filter rung. On iOS the link already reached the form because UIKit routes by the published scheme
and the scene delegate forwards it. Android had no door at all: `sortlens_mobile_open_url` was `cfg(target_os =
"ios")`, nothing declared the scheme, and `android-activity`'s native backend hands the app a JNI handle and a
looper rather than a Java object, so no code in the running app can call `getIntent`. Three pieces close it.
`apps/sortlens-mobile/src/pairlink.rs` gains the door `claim(url)` with an explicit answer, `Claim { Pairing,
NotAPairing, Nothing }`, and remembers what no frame has read as `Pending { Link(..), Refused }` — a refusal is
remembered *as itself*, so nothing downstream can parse it into a half-filled form. `fill` is still the only
thing that touches the fields, and the grammar is checked before it can. `crates/sortlens-mobile/src/entry.rs`'s
`sortlens_mobile_open_url` widens from iOS to both phone targets and answers the `Claim` instead of panicking or
raising; `lib.rs`'s frame matches `Pending` and says `That link is not a pairing link; the form is unchanged.`
for a refusal (a new row in all six catalogues). `xtask/src/android.rs` generates the bundle metadata the way
`ios.rs` generates its Info.plist: `cargo xtask android` writes `target/android-bundle/app.sortlens.mobile/`
holding the manifest — the native `NativeActivity` task with `MAIN`/`LAUNCHER`, and a second
`SortlensActivity` with the `VIEW`/`BROWSABLE` filter for scheme `sortlens`, `noHistory`, excluded from recents
and exported — and the Java that activity compiles from. That is the standard deep-link shape, and it is why a
link that starts the app and a link opened while it runs both reach the same statics. Fail-then-pass:
`pairlink::tests::a_link_that_is_not_a_pairing_is_refused_before_the_form_sees_it` was red against the tree
with no door (`claim` did not exist), and against the first bool-returning draft it failed on
`another app's link is taken over and refused` (left `false`, right `true`) — which is what moved the answer
from a bool to `Claim`, since a bare false could not distinguish "refused" from "nothing to read".
Files: `apps/sortlens-mobile/src/{pairlink,entry,lib}.rs`, `apps/sortlens-mobile/ios/main.m`,
`xtask/src/{android,main}.rs`, the six `crates/ui/src/i18n/*.tsv` catalogues, `docs/REMOTE.md`, this section
and `docs/ROADMAP.md`. Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p sortlens-mobile -p
sortlens-ui -p xtask --all-targets -- -D warnings`; `cargo test -p sortlens-mobile pairlink::` 6 passed;
`cargo test -p sortlens-ui i18n` 6 passed; `cargo xtask snapshot` 5 passed and every other gate in `cargo
xtask ci` ok, recorded in `CHECKPOINT.md`. `cargo xtask ci` itself is red on two files this commit does not
contain — a stale `BUNDLE_ID` fixture in the working tree's uncommitted `xtask/src/ios.rs`, and an untracked
`docs/SL-J12_MEDIA_PERF.md` — and that entry names both. Not run: `cargo xtask mobile` and any APK build
(this Mac has no Android NDK or Gradle host project), and `cargo xtask ios` (the iOS host change is a
signature, not a behaviour). **Next:** SL-J11.8's Android Keystore bridge, which needs the host project
this manifest is ready for; the sources loop's other phases are done.
**Progress (2026-12-07, main's phone frame is repainted by the run that failed on it).** `a71456d`
put the amber filter button in the canvas header and the committed `lavapipe/phone-charcoal`
baseline kept the header without it, so CI's `screenshots` job has failed
`a_phone_window_opens_on_the_grid` on every push since; this Mac has no lavapipe adapter, so the
failing run's upload is the paint: run `47882526773`'s `screenshot-set` artifact was adopted with
`SORTLENS_SNAPSHOT_SET=lavapipe cargo xtask screenshots --adopt`, and the committed frame is
byte-identical to its `phone-charcoal.new.png` (sha256 `9658d16e…`). Files: the one baseline,
`CHECKPOINT.md` and this note; no code, string or selection changed, and no `SL-J11.x` row moves
(the commits that earned them are already ticked). Gates: `cargo fmt --all -- --check` clean;
`cargo xtask snapshot` 5 passed; `cargo xtask ci` failed on the working tree's uncommitted `xtask/src/ios.rs` (`ios::tests::a_stopped_app_is_not_a_launch`)
and on two untracked documents it reads, none of them this slice's; `cargo xtask screenshots` cannot run on this Mac
(it compares against the unset-set root, where every scene mismatches this adapter). **Next:** SL-J11.8's Android
Keystore bridge, which still needs the host project its row names.
**Progress (2026-12-07, the open list stops retiring the rungs that shipped).** SL-J11.9's second
sweep, on the half of the README a reader scrolls to. Its "Library source (SL-J11)" bullet still said
the merged timeline "stays behind the owner's explicit opt-in, since nothing opens it yet" and named
"Android's intent filter and Keystore bridge" as one wait that needs "an Android host project this
tree does not have". Two of those three clauses stopped being true on 2026-12-07: Settings' `Open
both libraries` opens the page and a row opens its photograph in the owning library, and `cargo xtask
android` generates the intent filter the trampoline runs on. The bullet now names the whole built
surface — onboarding's source question, Settings' switch, the chip, the mirror's sync and reads, the
wire's writes and staged cull, the upload's dedupe, the merged timeline behind the opt-in — and
leaves the one real limit, the Keystore bridge, which waits on an Android host project this tree
generates but has no device here to verify. The gate that guards the open list
(`readme_open_list_names_sources`) keeps its row check; beside it `retired_sources_limits` folds that
section and refuses the two retired sentences (`nothing opens it`, `intent filter`), so a later edit
cannot quietly restore either one, and the folding `android_token_store` kept to itself is now one
`fold_claims` both call. The dated notes above still record what was blocked then; only the list a
reader takes as today is checked. Fail-then-pass: with the check and the old bullet, `cargo xtask
docs` exited 1 with both problems (the merged timeline, then the intent filter) beside another loop's
untracked `docs/SL-J12_MEDIA_PERF.md`; after the rewrite it prints that file alone. Files: `README.md`,
`xtask/src/main.rs`, this section, `CHECKPOINT.md`. Gates: `cargo fmt --all -- --check` clean; `cargo
clippy -p xtask --all-targets -- -D warnings` exit 0; `cargo test -p xtask the_sweep_reports_an_open_list`
2 passed; `cargo xtask docs` 1 problem (the other loop's untracked document, none of this tick's);
`cargo xtask snapshot` 5 passed; the full `cargo xtask ci` stopped where the previous two entries
record, on another loop's uncommitted `xtask/src/ios.rs` (`ios::tests::a_stopped_app_is_not_a_launch`,
102 passed against 1 failed), and its docs step also reads that loop's untracked
`docs/SL-J12_MEDIA_PERF.md`. No `SL-J11.x` row moves: SL-J11.8 stays open for the Keystore bridge.
**Progress (2026-12-07, Android seals its pairing away behind the AndroidKeyStore).** SL-J11.8's last
rung, the Android Keystore bridge the honest note in `docs/REMOTE.md` was waiting on. It is a Rust
vault, not a Java one: `apps/sortlens-mobile/src/sealed.rs` is `SealedVault<S: Sealer>` — one small
JSON map sealed whole into `secrets.sealed` (`0600`, beside the catalogue) as
`v1:<iv hex>:<ciphertext hex>` — and `KeystoreSealer` is the one `Sealer`: it reaches
`java.security.KeyStore` (`AndroidKeyStore`, the key under `sortlens.secrets.v1`, AES-256-GCM, no
padding, no user-auth prompt) and `javax.crypto.Cipher` through the `jni` 0.22 that
`android-activity` already links, so there is one VM singleton and no new `unsafe` door in this
crate; every call answers `None` where no VM runs or the framework raises, and the raised exception
is cleared before the thread is used again. Three rules make it safe to ship without a device: the
document is versioned and refused rather than guessed at when it is another version or damaged; the
plaintext file an earlier build wrote is still read, and the first read of a key seals it and then
deletes the plaintext copy, so an upgrade does not strand a pairing; and a key store that refuses
the seal leaves the secret in that owner-only file instead of losing it, which is the one case
`docs/REMOTE.md` still names. `secret::open` returns the sealed vault on Android and the Keychain
on iOS; `write_private` is the crate's one owner-only writer. Files:
`apps/sortlens-mobile/src/{sealed,secret,lib}.rs`, `apps/sortlens-mobile/Cargo.toml` (and its lock
row), `docs/REMOTE.md`, `README.md`, `docs/ROADMAP.md`, `CHECKPOINT.md`, this note; no string, so no
catalogue row. Fail-then-pass: `cargo test -p sortlens-mobile sealed` was red on the first draft
(`E0432` unresolved `jni` with no dependency, then `E0277` on `cast_local` of a returned
`JObject`) before `JByteArray::cast_local` and the upcasting `From` impls made the six pass.
Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p sortlens-mobile --all-targets --
-D warnings` exit 0; `cargo test -p sortlens-mobile sealed` 6 passed; `cargo xtask snapshot` and
`cargo xtask docs` recorded in `CHECKPOINT.md`; `cargo xtask ci` stopped on another loop's
uncommitted `xtask/src/ios.rs` (`ios::tests::a_stopped_app_is_not_a_launch`, 102 passed, 1 failed),
none of it in this commit. Not run: `cargo xtask mobile` — this Mac has no Android NDK, so the
framework calls themselves (key generation, `Cipher` init, GCM) stay **unverified on a device**, and
`cargo xtask screenshots` (no scene configures a secret). Nothing reads the picture, so no screenshot
scene can prove it. **Next:** SL-J11.8 is ticked; the sources loop's phases are done except the
device walk that would exercise the Keystore on real hardware.

**Progress (2026-12-07, the fallback copy is the newer one).** SL-J11.8's Keystore bridge shipped a
fallback rule whose two copies could disagree. A seal the key store refuses wrote the secret to the
`0600` file (`secrets.json`) and left the sealed document alone, while a read prefers the sealed
document — so after the first refused seal the token read back was the older sealed one and the
newer one sat in the file unseen. A key store that refuses seals but still opens them (a key the
person re-created, a rebooted key chain the framework keeps) would then keep opening the phone with a
token its re-pair had replaced, and the pin shown would be the old one. `SealedVault::fall_back` now
retires the document it could not replace: it moves every secret that document held into the file,
writes the newer one there, and removes the document, so the fallback is the copy this vault reads
and the two can no longer disagree. `migrate` re-reads the document before taking a key out of the
file, because a refused write while draining may already have moved it, and the file loses a key
only when the sealed copy demonstrably holds it. `docs/REMOTE.md`'s Android paragraph says the same
rule in the guide a reader trusts. Files: `apps/sortlens-mobile/src/sealed.rs`, `docs/REMOTE.md`,
this section, `docs/ROADMAP.md`, `CHECKPOINT.md`; no string, so no catalogue row. Gates:
`cargo fmt --all -- --check` clean, `cargo clippy -p sortlens-mobile --all-targets -- -D warnings`
exit 0, `cargo test -p sortlens-mobile sealed` 7 passed, `cargo xtask snapshot` 5 passed; `cargo
xtask ci` stopped at `test --workspace` on another agent's uncommitted `xtask/src/ios.rs`
(`ios::tests::a_stopped_app_is_not_a_launch`), and `cargo xtask docs` on that loop's untracked
`docs/SL-J12_MEDIA_PERF.md`; every other gate `ci` lists passes on its own. Fail-then-pass:
`sealed::tests::a_fallback_secret_is_not_shadowed_by_a_sealed_copy_the_key_store_would_not_replace`
was red against the shipped code — `assertion left == right failed: the fallback's newer secret is
the one read back, left: Some("6f1d2c…") [the stale sealed token], right: Some("f0e1d2…")` — and
is green after `fall_back`, with the other six `sealed` tests still green.

**Progress (2026-12-07, forgetting outlives a key store that will not replace the document).** The
fallback rule closed one hole and left its mirror image open. `SealedVault::delete` removed the key
from the sealed document and, when the key store refused that replacement, still deleted only the
plaintext copy and reported nothing — so the document that could not be replaced was read back by the
next `get`, and a revoked or forgotten pairing survived the relaunch it was meant not to. The write
is now checked: a refused replacement moves the secrets the document still holds into the owner-only
file, retires the document, and only then deletes the forgotten key from the fallback, so forgetting
takes the key out of both copies and keeps the other one (the pin in this case). A document that
cannot be opened at all is still removed, as before, because Revoke must not be a promise the phone
breaks. Files: `apps/sortlens-mobile/src/sealed.rs`, `docs/REMOTE.md`, this section and
`docs/ROADMAP.md`; no string, so no catalogue row. Fail-then-pass:
`sealed::tests::forgetting_outlives_a_key_store_that_would_not_replace_the_document` was red against
the shipped code — `assertion left == right failed: the token a refused re-seal could not remove from
the document must not come back, left: Some("6f1d2c…"), right: None` — and green after, with the
other seven `sealed` tests still green. Gates: `cargo fmt --all -- --check` clean; `cargo clippy -p
sortlens-mobile --all-targets -- -D warnings` exit 0; `cargo test -p sortlens-mobile sealed` 8 passed;
`cargo xtask snapshot` 5 passed; `cargo xtask ci` recorded in `CHECKPOINT.md` (it stops on another
loop's uncommitted `xtask/src/ios.rs` and its untracked `docs/SL-J12_MEDIA_PERF.md`, neither in this
commit). Not run: `cargo xtask mobile` — no Android NDK here, so the framework calls stay unverified
on a device. **Next:** the sources loop's phases are all built; the only proof left is the Keystore
walk on an Android device this machine does not have.

**Progress (2026-12-07, the sources row closes on its last rung and the gates stop naming the retired limit).**
SL-J11.8 is ticked and SL-J11 is closed: every sub-rung above had already landed, and the only proof
outstanding is the AndroidKeyStore walk on hardware this tree does not have, recorded in the sub-rung
rather than claimed. The closure's own change is the paired gates. `docs/REMOTE.md` already said
Android seals the token and the pinned fingerprint into one `0600` document under an AndroidKeyStore
key, with the plaintext file only as the fallback, while `cargo xtask docs` still required the
pre-bridge sentence ("a file rather than the Keystore") and would have failed a guide that stopped
promising the file. The token gate now requires the sealed copy and its fallback, refuses the retired limit and
the stronger "the token is in the Android Keystore" claim, and requires this section to record the
same. README's status count and its open list are now read from `docs/ROADMAP.md`'s `3b.`/`3c.`
checkboxes: `One buildable row stays open` names SL-J10, the SL-J11 bullet is a dated `Closed` note,
and the list refuses the retired "waits on a host project" claim. Fail-then-pass: `xtask`'s
`the_sweep_reports_a_readme_that_keeps_a_closed_source_row_open` and
`the_sweep_reports_a_status_paragraph_that_counts_a_closed_row_as_open` did not compile against the
previous tree (`E0425`, no such functions) and pass now;
`the_android_token_store_note_names_the_sealed_copy_and_its_fallback` replaces the pre-bridge test and
requires the copy the bridge makes. Files: `README.md`, `xtask/src/main.rs`, `docs/ROADMAP.md`, this
section and `CHECKPOINT.md`; no interface string, so no catalogue row. Gates: `cargo fmt --all --
--check` clean; `cargo clippy -p xtask --all-targets -- -D warnings` exit 0; `cargo test -p xtask
--bin xtask -- --skip ios::tests::a_stopped_app_is_not_a_launch` 103 passed (the skipped test is
another loop's uncommitted `xtask/src/ios.rs`, not in this commit); `cargo xtask snapshot` 5 passed;
`cargo xtask layers` ok; `cargo xtask docs` clean except another loop's untracked
`docs/SL-J12_MEDIA_PERF.md`; `cargo xtask ci` recorded in `CHECKPOINT.md`. Not run: `cargo xtask
mobile` (no Android NDK) and `cargo xtask screenshots` (nothing paints). **Next:** nothing buildable
in SL-J11; the loop is closed and the only remainder is the on-device Keystore walk. The lease is
left disabled for that reason.

## Next slice and execution rules

**Latest (2026-12-04, Android's back key leaves the phone's page and viewer).** winit hands Android's
`AKEYCODE_BACK` to egui as `Key::BrowserBack`; the shell had no match for it, so back did nothing.
`show` now folds that key into `system_back` and consumes it, and the frame keeps `system_back` alive
while a page is open, which also repairs the iOS edge gesture on every page (it had closed the viewer and
the shelf but not Albums, Places, Settings and the rest). The key is tested at the exact `egui` event
boundary in `the_android_back_key_leaves_the_phone_page_and_the_viewer`, which closes the Albums page and
then the viewer. Next: press it on an Android device when an NDK/emulator exists; the existing page and
viewer gestures stay covered by their tests, and SL-J11 phase 3 still belongs to the sources loop.

**Latest (2026-12-04, the phone's shell ends above the keyboard).** The gap was observed on the booted iPhone 17
simulator, not inferred: opening Search raised the keyboard over the whole bottom bar and the end of the results, and
the host reported only UIKit's `safeAreaInsets`, which do not grow for the keyboard. `apps/sortlens-mobile/ios/main.m`
now observes `UIKeyboardWillChangeFrameNotification` once on the window the app draws into, converts the end frame
into that window's coordinates, and reports only the overlap reaching its bottom edge — zero for a floating iPad
keyboard that does not reach it, a missing frame, or no window. `entry.rs`'s `sortlens_mobile_keyboard_inset` hands the
height in points to the new `src/keyboard.rs` (an atomic height, a finite non-negative value or down, the remembered
egui context woken only on change), and `lib.rs`'s `layout_insets` uses the larger of the home indicator's 34 points
and the keyboard for the shell's child `Ui` and `UiState::safe_bottom`, while the safe bands still paint only the real
safe area. Desktop and Android see a zero keyboard and the same bottom inset as before.
- **Fail-then-pass.** Red first: with `layout_insets` returning its safe area unchanged,
  `the_keyboard_lifts_the_shell_above_its_top_edge` failed at `left: 34.0, right: 336.0`, and passes now; `keyboard.rs`
  also pins the clamp (`NaN`, infinity, negative, zero → zero) and that a frame reads the last reported height.
  `the_host_reports_the_keyboard_frame_to_rust` pins the observer, the end-frame key, the window conversion, the Rust
  entry point, and both before `sortlens_ios_main`. On the previous installed build,
  `scripts/maestro/phone-keyboard.yaml` typed `final` and then failed its last step because the tap meant for the bar
  hit the keyboard's `123` key (the debug screenshot shows the symbols page, not the grid); on this build the walk
  sees `2 results for "final"` with the bar above the keys, taps it, and reaches the Library's `All Photos`. The
  screenshot shows the bar's plate ending at the keyboard's top edge.
- **Gates.** `cargo test -p sortlens-mobile --lib` (131), `cargo clippy -p sortlens-mobile -p xtask --all-targets -- -D
  warnings`, `cargo fmt --all -- --check`, the full `cargo xtask ci` (exit 0), `cargo xtask docs`, `cargo xtask
  snapshot` (every published output unchanged), `cargo xtask mobile ios` (the `aarch64-apple-ios` check, exit 0) and
  `cargo xtask ios sim` (built, installed, launched) with the Maestro walk above. Not run: `cargo xtask mobile
  android` (no NDK on this Mac: `ANDROID_NDK_HOME` unset and no `aarch64-linux-android-clang`), `cargo xtask deny`
  (the AppleDouble advisory-cache parse failure), `cargo xtask screenshots` (no desktop scene changed) and the
  on-device pass (both phones `unavailable`).
- **Known deviations.** The keyboard is read as a layout inset, not as a resize or a route change; a hardware
  keyboard posts no frame, and the observer leaves a keyboard-up screen lifted until UIKit posts the next frame, so
  rotating or backgrounding with the keyboard up is unverified. Files: `apps/sortlens-mobile/ios/main.m`,
  `apps/sortlens-mobile/src/{entry,keyboard,lib}.rs`, `xtask/src/ios.rs`, `scripts/maestro/phone-keyboard.yaml`, this
  doc and `docs/ROADMAP.md`. Next: M1's real-device launch when a phone is available, then M2's keyboard row at the
  remaining sizes and in landscape.

**Latest (2026-12-04, a launch the gate reports is a process still running).** The gap was read from
`xtask/src/ios.rs` and from the command's own output, not inferred: `install_and_launch` read the app's
`launch-report.log`, let a newer failure win, and then printed "launched" — but a build that traps after its
first report line writes no failure of its own, so the command whose job is to tell a launch from a black
screen could still call a dead process launched. It now keeps the pid `simctl launch` answers
(`parse_launch_pid`), asks `simctl spawn booted launchctl list` for that pid's
`UIKitApplication:app.sortlens.mobile[…]` job after the 1.2 s settle (`app_is_running`), and fails with the
app's newest line and pid when the job is gone; a `launchctl` read that fails stops the command instead of
assuming health. The success line names the booted device and runtime from `simctl list devices booted`
(`booted_simulator`), so the OS a run used is observed each time rather than repeated from a note written on
an earlier day.
- **Fail-then-pass.** Red first: with the helpers absent, `cargo test -p xtask --bin xtask
  a_stopped_app_is_not_a_launch` failed to compile with ten `E0425` errors (`cannot find function
  app_is_running`/`parse_launch_pid`/`booted_simulator`), and both tests pass now. The liveness branch was
  then proved end to end without a test hook: `cargo xtask ios sim` run while another shell terminated the
  newly launched app 0.3 s later exits 1 with `the app wrote foreground at 1796429158748833 (pid 83352) and
  then stopped; it is not running`; the same command alone exits 0 with `launched app.sortlens.mobile on
  iPhone 17 (iOS 27.0) (pid 82471); the newest report line is foreground at 1796429115181702; the process is
  still running`. The checked-in tests are `a_stopped_app_is_not_a_launch` (the pid's own job is this
  launch; another pid, no job, or a bundle id merely starting with ours is not; the pid parse accepts
  `app.sortlens.mobile: 74452` and rejects empty or non-numeric answers) and
  `the_launch_names_the_runtime_it_ran_on` (a `-- iOS 27.0 --` header with a `(Booted)` line reads
  `iPhone 17 (iOS 27.0)`; a shutdown-only list names none).
- **Evidence.** The handoff folder the M0 audits read is gone from this Mac: `ls
  ~/Documents/sortlens-mac-handoff-20260504-190347-main` answers `No such file or directory` (ENOENT, not
  the 2026-11-28 `Operation not permitted`), `~/Documents` holds only `.DS_Store` and `.localized`, and
  no `sortlens*` entry remains. The audits above stand as read on their dates; the screens they did not
  reach stay unaudited. M0's evidence bullet and this doc's evidence section now say so, so no later tick
  reads the 2026-11-29 grant as present access.
- **Gates.** `cargo test -p xtask` (86 bin tests and the vendored-winit test), `cargo clippy -p xtask
  --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full `cargo xtask ci`, `cargo xtask docs`
  and `cargo xtask snapshot` all exit 0; `cargo xtask ios sim` twice (the live launch and the killed launch
  above). Not run: `cargo xtask deny` (this Mac's advisory cache recreates AppleDouble `._RUSTSEC-…` files
  and cargo deny fails to parse them), `cargo xtask screenshots` (the known `CRAFT_FONTS_DIR` font-gap
  baseline; this slice paints no scene), `cargo xtask mobile`/`cargo xtask ios device` (no app,
  host-bridge or device-linking change in this tick) and the on-device pass (probed this tick: Xcode 27.2,
  an iPhone 17 simulator on iOS 27.0, and every `iphoneos` entry in `xcrun xcdevice list` reports
  `available: false`; signing identities exist and their names and numbers stay out of the repo).
- **Known deviations.** The check trusts `launchctl list`'s text shape (a test pins the form this Xcode
  prints); a `launchctl` read that fails stops the command rather than reporting an unverified launch. The
  runtime name is metadata: if `simctl` stops naming the booted device, the command still reports the live
  launch, without the OS. Files: `xtask/src/ios.rs`, this doc and `docs/ROADMAP.md`. Next: M10's
  independently observed on-device acceptance when a phone is available, then the remaining M10 rungs; the
  M0 matrix's unaudited screens wait on the owner restoring the handoff folder, not on inference.

**Previous (2026-12-04, the phone's Backup page reopens the rollback folder as the library).** The gap was read
from this doc's own tail and from `apps/sortlens-mobile/src/backup.rs`, not inferred: `adopt` recorded the
folder a verified restore replaced and `rollback` answered it, but nothing ever read that record back — the phone
opened the restored folder for good, so a restore that opened the wrong backup left the person in a folder they did
not choose with no door to the one it replaced. `backup.rs` gains `reopen(data_dir)`: it re-reads the record
(`Ok(None)` when none is recorded or the folder was deleted in Files, because `rollback` only answers folders that
still exist), opens the recorded folder with `Engine::open` *before* it calls `adopt`, and answers the engine on the
reopened library with the same `AdoptReport` `adopt` gives — so the record swaps both ways: the reopened folder is
the library and the folder being left becomes the next rollback, and neither folder is written by either swap.
`Ok(None)` and `Err` leave the record and the open library alone (`Err` is a recorded folder this app cannot
open). The iOS/Android host (`apps/sortlens-mobile/src/lib.rs`) calls it in `reopen_rollback_library`, swaps the
engine, refreshes `ui.phone_rollback` and says both: the notice reads "Reopened {folder} — that folder is the open
library now; {previous} is kept as the rollback folder", no record reads "No rollback folder is recorded; a restore
that replaces this library records one", and a folder that cannot be opened is its own sentence. `App::new` reads
`rollback_name(&data_dir)` at launch and `restore_library` refreshes it after adopting, so the row is offered on
the frame after a restore. The shell (`crates/ui/src/shell.rs`) gains `UiState.phone_rollback: Option<String>` —
the host's read of the record's folder name; the shell never touches the filesystem — and `phone_backup_page`'s
last section paints `Reopen {folder}…` while the record names a folder still on disk, with "Reopening it makes this
library the rollback folder; neither copy is written.", and with no record paints no row and says "No restore has
replaced this library yet". Six new catalogue rows in all six catalogues; the desktop host's new arm notices
"Reopen the rollback folder is the phone's; a desktop restore already asks where the restored library goes".
- **Fail-then-pass.** Red first against the real previous build. `the_phones_backup_page_reopens_the_rollback_folder`
was run with this tick's third section removed from `phone_backup_page` and failed on its first assertion, `the page
says why there is no way back yet: ["The newest backup that verifies is opened …", "Restore into a folder…", … "Close",
"Backup", …]` (the previous page's labels, no `Reopen ` row), and it passes now. With `backup::reopen` removed,
`cargo test -p sortlens-mobile --lib reopening_` failed to compile with the compiler's `E0425 cannot find function
`reopen` in module `backup`` (once for the host's call, three times in the tests), and passes now:
`reopening_the_rollback_folder_walks_both_libraries_without_writing_either` opens the rollback folder's engine
(reading the `1` given after the backup), walks a second tap back to the restored folder (reading the backup's `4`),
and reopens both folders with `Engine::open` to prove neither was written; `reopening_without_a_record_is_nothing_and_records_nothing`
pins `Ok(None)` with the app's own folder still the library and no rollback recorded. The existing backup tests stay
green.
- **Gates.** `cargo test -p sortlens-ui --lib` (404), `cargo test -p sortlens-mobile --lib` (123),
`cargo clippy -p sortlens-mobile -p sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the
full `cargo xtask ci`, `cargo xtask docs` and `cargo xtask snapshot` (exit 0). Not run: `cargo xtask deny` (this
Mac's advisory cache recreates AppleDouble `._RUSTSEC-…` files and cargo deny fails to parse them),
`cargo xtask screenshots` (the known `CRAFT_FONTS_DIR` font-gap baseline; this slice paints no new scene),
`cargo xtask mobile` (no host-bridge change; probed this tick, not inherited: Xcode 27.2 is installed, an iPhone 17
simulator is booted, the only `iphoneos` entry in `xcrun xcdevice list` reports `available: false`, and one Apple
Development identity exists — its name and numbers stay out of the repo) and the on-device pass (both phones
`unavailable`).
- **Known deviations.** The swap is one row that walks both directions rather than the handoff's two separate
menus, and reopening is a page action, not a pushed route with its own back button; the engine swap also leaves the
grid's sort/filters as the person left them, so the reopened library is shown through the same choice. Files:
`apps/sortlens-mobile/src/backup.rs`, `apps/sortlens-mobile/src/lib.rs`, `crates/ui/src/shell.rs`, the six
`crates/ui/src/i18n/*.tsv` catalogues, this doc and `docs/ROADMAP.md`. Next: M10's independently observed on-device
acceptance when a phone is available (the restore and the way back both need a walk on the glass), then the remaining
M10 rungs this doc still names; the parity matrix's unchecked screens wait on their audits, not on inference.

**Previous (2026-12-04, the phone opens the folder a verified restore unpacks).** The gap was read from
`apps/sortlens-mobile/src/backup.rs` and `apps/sortlens-mobile/src/lib.rs`, not inferred: `restore` unpacked
the archive into a fresh `Restored <stamp>` folder beside it and handed the path back only for the notice
("Restored … — open that folder to use it"), while `App::new` opened `places::library_dir`
(`data_dir/Library`) at every launch — the phone named a folder the person has no picker for and kept losing
the restore it had just verified. `backup.rs` now owns the phone's library choice: `open_library` answers the
folder a verified restore adopted, or the app's own `data_dir/Library` when nothing was adopted or the adopted
folder is gone (a folder deleted in Files is no library to open, rather than a launch that refuses); `rollback`
answers the folder the open library replaced; and `adopt` writes the rollback record first and the choice
second, so a choice that landed without a rollback cannot open a library the person cannot leave. Both
records are written atomically (temp then rename, the same `photos_page::write` rule) into the app's own
directory, relative to the iOS container when the path lives under it — the rule `roots_in_previous_containers`
already keeps — so a container the OS moves takes the record with it. `App::new` opens `backup::open_library`,
and `restore_library` opens the restored folder with `Engine::open` before it adopts it, so a folder this app
cannot read is not made the one the next launch opens; then it swaps the engine, leaves the previous library
untouched as the rollback folder, and says both: the notice reads "Restored {files} file(s) into {folder} —
that folder is the open library now; {previous} is kept as the rollback folder" and the Backup page's note
says "The newest backup that verifies is opened as this phone's library; the previous one is kept, untouched,
as the rollback folder." — both changed in all six catalogues, the note's key renamed. The leftover doc lines
a previous tick left over `back_up_library` and `share_photos` are gone, and `restore_library` carries the doc
for what it now does.
- **Fail-then-pass.** Red first against the real previous build: with the old `backup.rs` in place the new
functions were absent, so `cargo test -p sortlens-mobile --lib a_verified_restore_opens` failed to compile
with the compiler's `E0425 cannot find function open_library in module backup` (and the host's `backup::adopt`
call at `apps/sortlens-mobile/src/lib.rs:766`), the exact API the tests and the host need. Once they existed,
`a_recorded_library_survives_the_app_container_moving` and
`a_recorded_library_deleted_in_files_falls_back_to_the_apps_own_folder` were handed `None` for the rollback,
because the fixture had not opened the app's own library first; creating that folder (what `App::new` does)
made them pass. The four new tests now pin: the restored folder is opened as the library and the previous
stays the rollback, each read back with `Engine::open` (the restored showing the backup's `4`, the rollback
the `1` given after it — the previous library was not written); a recorded library deleted in Files falls
back to the app's own folder with the rollback still recorded; adopting a folder that is gone is a sentence
naming it and records nothing; and outside a container the record keeps the absolute path while after the
container moves the record holds none of the old container's name. The existing backup tests stay green.
- **Gates.** `cargo test -p sortlens-ui --lib` (403), `cargo test -p sortlens-mobile --lib` (121),
`cargo clippy -p sortlens-mobile -p sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all -- --check`,
the full `cargo xtask ci`, `cargo xtask docs` and `cargo xtask snapshot` (exit 0). Not run: `cargo xtask
deny` (the known AppleDouble advisory-cache parse failure on this machine), `cargo xtask screenshots` (the
known font-gap baseline; this slice paints no new scene), `cargo xtask mobile` for the two phone targets (no
host-bridge change) and the on-device pass (probed this tick: Xcode 27.2 is installed, an iPhone 17 simulator
is booted, the only `iphoneos` entry in `xcrun xcdevice list` reports `available: false`, and one Apple
Development identity exists — its name and numbers stay out of the repo).
- **Known deviations.** The phone still offers no way back to the rollback folder: the record is written and
`rollback` answers it, but no Backup page row reopens it, so the two-way swap waits for the next slice. The
`Restore into a folder…` label also still says folder though a verified restore now opens as the library.
- **Files.** `apps/sortlens-mobile/src/backup.rs`, `apps/sortlens-mobile/src/lib.rs`, `crates/ui/src/shell.rs`,
the six `crates/ui/src/i18n/*.tsv` catalogues, `docs/MOBILE_PLAN.md`, `docs/ROADMAP.md` and `CHECKPOINT.md`.
- **Next.** The Backup page's way back: a row that reopens the rollback folder as the library — putting the
choice back through `backup::adopt` with the recorded rollback as the folder to open, so the folder being
left becomes the next rollback, and swapping the engine without writing either folder, with a test walking
both directions — or M10's independently observed on-device acceptance when a phone is available.

**Previous (2026-12-04, the phone's restore takes the newest backup that verifies).** The finding is read from
`apps/sortlens-mobile/src/backup.rs`, not inferred: `latest` listed the phone's folder and answered the newest
`…-sortlens-library.backup` by modification time (ties falling back to the whole name) without reading it, and the
host handed that path straight to `Engine::import_backup`. The archive's CRC32 exists for exactly this folder — the
one the Files app writes into on iOS — so a truncated or hand-edited copy was chosen, `import_backup` refused it
after reading, and a person whose phone held an older archive that still verified was answered nothing at all; the
page's own sentence promised "The newest backup is restored into a new folder beside it". `latest` now returns
`Result<Option<PathBuf>, String>`: it orders the folder's archives newest first on the same (modified, name) key,
reads each through `sortlens_catalog::backup::read` — the format's schema and every file's CRC32, checked before
anything is unpacked — and answers the newest one that verifies. An archive that fails is skipped and left where
the person put it, so a damaged newest file no longer hides an older good one; a folder whose every archive is
damaged answers the newest failure as a sentence naming the file instead of `None`, whose old reading was "no
backup"; an absent or empty folder is still `Ok(None)`. The host's `restore_library`
(`apps/sortlens-mobile/src/lib.rs`) matches the three answers: the verified source restores into a fresh
`Restored <stamp>` folder as before, no archive keeps the existing "No backup file is in the phone's backup
folder." sentence, and a damaged one is its own sentence rather than a second silent empty folder. The Backup
page's note (`crates/ui/src/shell.rs`) now says "The newest backup that verifies is restored into a new folder
beside it; the open library is not touched.", and that row changed in all six catalogues. Red first, and really
against the old answer: with the newest-on-disk body in place the new tests failed with
`left: "…/Documents/1796349664-1-sortlens-library.backup", right:
"…/Documents/1796349664-sortlens-library.backup"` (`a_damaged_newest_backup_does_not_hide_the_older_verified_one`
was handed the damaged newest archive) and with `no backup verifies: Some("…/Documents/1796349664-sortlens-library
.backup")` (`a_folder_whose_only_backup_is_damaged_names_it_and_unpacks_nothing` was handed a file it must name,
not restore); both pass now, and the folder with no archive stays quiet. Tests: those two plus
`a_folder_with_no_backup_at_all_is_not_an_error`, with the existing
`a_backup_is_a_new_file_each_time_in_the_phones_folder` and
`a_restore_unpacks_beside_the_library_and_leaves_the_open_catalog_alone` re-pointed at the new answer. Known
deviations and limits: a restore still unpacks beside the archive and the phone still cannot open the restored
library from inside the app — the page names the folder and the person has no picker — so the restore path's last
step (opening the restored folder as the phone's library, without writing the open catalog) is the next slice;
the host's refusal sentence is the format's own words rather than a catalogue row, the same as the engine errors
the Settings page already paints; and the Files/Documents round trip on a real iPhone remains the on-device
acceptance's, not this host test's. Gates this tick: all 403 `sortlens-ui` unit tests, all 117
`sortlens-mobile` unit tests, `cargo clippy -p sortlens-mobile -p sortlens-ui --all-targets -- -D warnings`,
`cargo fmt --all -- --check`, the full `cargo xtask ci`, `cargo xtask docs` and `cargo xtask snapshot`.
Not run: `cargo xtask deny` (this Mac's advisory cache recreates AppleDouble `._RUSTSEC-…` files and cargo deny
fails to parse the database) and an on-device pass (probed this tick, not inherited: Xcode 27.2 is installed, an
iPhone 17 simulator is booted, the only `iphoneos` entry in `xcrun xcdevice list` reports `available: false`, and
one Apple Development identity exists — its name and numbers stay out of the repo). Files:
`apps/sortlens-mobile/src/backup.rs`, `apps/sortlens-mobile/src/lib.rs`, `crates/ui/src/shell.rs`, the six
`crates/ui/src/i18n/*.tsv` catalogues, this doc, `docs/ROADMAP.md` and `CHECKPOINT.md`. Next: the phone-side
restore path's last step — opening the folder a verified restore just unpacked as the phone's library, without
writing the open catalog and keeping the previous one as its own rollback folder — or M10's on-device acceptance
when a phone is available.

**Previous (2026-12-03, the phone's Library names the folders on a volume that is gone).** The finding is read
from the handoff, not inferred: `ios-app/app/(tabs)/index.tsx` wraps the Library tab's `ZoomBar` in a
`styles.zoomWrap` view (418) and paints, above it and inside that wrap, the handoff's offline-folder banner
only while `offlineFolderCount > 0` (419): a `styles.offlineBanner` row — 12/10 padding, an 8-point gap, a
10-point radius, a hairline border and the surface fill (563–574) — holding an `Ionicons`
`cloud-offline-outline` at 18 points in `textSecondary` (421) and `{n} folder{s} offline — some photos may
not load` at 13 points (422–424), where `folder` pluralises on the count. The pushed `/grid` route paints
none of it: the banner belongs to the tab, above the zoom bar, not to a scope the grid is showing. The phone
had the sidebar's `· away` count and each missing cell's badge but no line over the grid, so a person reading
the grid had to count the missing cells to learn why. `crates/ui/src/shell.rs` now has
`phone_offline_folders` (counts the roots whose `RootVolume.mounted` answered `Some(false)` and never
`None`, the same evidence rule `folder_row_count` keeps: a platform that cannot answer is not a missing
drive), `phone_offline_sentence` (one folder and several through two singular/plural catalogue rows with
`format_count`, so an Arabic line carries Arabic-Indic digits rather than Latin ones),
`phone_library_is_whole` (the phone, `View::Library`, no folder scope, no collection, no memory, no search
and no viewer) and `phone_offline_banner` (the surface row, the 18-point glyph named `Offline folders`
through `crate::a11y::label_widget` so a reader is not handed the glyph's file stem, the sentence a
`Label` of its own words, and nothing at all at a count of zero). `canvas` paints it after the header and
before `phone_zoom_bar`, and only while `phone_library_is_whole` holds. `assets/icons/cloud-off.svg` joins
the stroke set as `Icon::CloudOff` — a cloud with a slash, `currentColor`, the catalogued 2-unit stroke,
the 24-unit square the set draws on — so `Icon::ALL` is 47 and the glyph's own test covers it; the three
rows — `{n} folder offline — some photos may not load`, its plural and `Offline folders` — joined all six
catalogues. Red first: the new test failed to compile on the absent helpers; once they existed the glyph
assertion failed with `the cloud-off glyph is eighteen points: []` because the banner alone painted no
loader (the same first-frame trap the Welcome glyph test records); with `crate::icons::install` the banner
reads the picture, the sentence and the 8-point gap between them. Tests:
`the_phones_library_banner_names_the_folders_whose_volumes_went_away` pins the decision
(`Some(false)`, `Some(true)` and `None`), both sentences, the 18-point picture, the 8-point gap, the silent
zero and every guard, then paints the real phone library and requires no line; the existing
`the_enum_the_catalog_and_the_folder_name_the_same_icons` and `every_icon_rasterises_to_something_visible`
cover the new glyph. Known deviations and limits: the positive engine branch cannot be produced on this
machine, because a fixture root is a real folder on a mounted volume, so the decision and the paint are
tested directly and the call site is read — the same precedent as the sidebar's `· away` test; on iOS every
root lives under `/`, which is always mounted, so the line is real on Android removable storage (and any
host that reports a root's mount gone) and dormant on this iOS build, recorded rather than papered over; and
there is no Maestro flow because a simulator has no volume to unmount. Gates this tick: all 403
`sortlens-ui` unit tests, `cargo clippy -p sortlens-ui --all-targets -- -D warnings`,
`cargo fmt --all -- --check`, the full `cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask a11y`,
`cargo xtask docs`, `cargo xtask mobile` for both phone targets and `cargo xtask deny`, all exit 0. Not
run: `cargo xtask screenshots` (the known unset `CRAFT_FONTS_DIR` font-gap failure) and an on-device pass
(both physical iPhones report `unavailable`, so the frame is verified in the accesskit tree the iOS host
hands the simulator, not in a device pass). Next: M10's on-device acceptance when a phone is available;
until then the phone-side restore path for a verified library backup.

**Previous (2026-12-03, the phone's Albums page heads the handoff's `People & Places` section with its `Places` row).** The audit is `(tabs)/albums.tsx` (543–557): a `People & Places` heading between the collections and the media types, with `People` ("Review face groups and add names", pushing `/people`) and `Places` ("Photos with GPS", pushing `/places` with no browse params). The phone's Albums page had no such section, so the whole library's map was reachable only through `More`. `AlbumChoice::Places` and the `Places` row in `albums_page_body` (`crates/ui/src/shell.rs`) now close the page and `activate_view(View::Places)` over the whole library, carrying the library's located count; `People` stays withheld until M8's face groups the way the album menu withholds `Upload`, and `People & Places` is the tick's one new catalogue row. Red first: `the_phones_albums_page_opens_the_places_it_holds` failed on the absent heading and now reads the section, the row's `Places, 3`, the map's sentences and the grid behind Escape. Gates: `cargo test -p sortlens-ui --lib` (402), clippy, fmt, `cargo xtask ci` (exit 0), snapshot, `cargo xtask mobile android`/`ios` (exit 0) and `maestro test scripts/maestro/phone-albums-places.yaml` walked the installed simulator build from `Library` → `Albums` → `People & Places` → `Places, 0` → the library's map page (its empty sentence, the six fixtures carry no GPS) → `Close` → the grid (exit 0); not run: `cargo xtask deny` (the advisory cache's AppleDouble `._RUSTSEC-…` files fail to parse), screenshots (the font-gap baseline) and the on-device pass (both phones `unavailable`). Known deviations: one row where the handoff has two, and the map's back closes to the grid rather than the Albums page it was pushed from. Files: `crates/ui/src/shell.rs`, the six catalogues, the Maestro flow, this doc and `docs/ROADMAP.md`. Next: the people page, which needs M8's face groups; M10's on-device acceptance waits on a phone, and the `.ipa`/AAB on the owner's Apple identity.

**Previous (2026-12-03, M5's album menu heads its rows with the album's own cover).** The handoff's `AlbumOverflowMenu.tsx` heads its rows with the scope's 44-point cover beside the album's name and count, and the phone's menu painted only the count. `phone_album_menu_header` in `crates/ui/src/shell.rs` now paints the scope's first frame through `thumbs.sharp_or_blur` in a 44-point square (the `IMG` plate when no texture is resident) beside the count, an `Image` named `Cover of {title}`, and the count a `Label`; `phone_album_menu_page` takes `thumbs`, both the collection menu and the recycle bin's carry the cover, and no catalogue row is new. Red first: `the_phones_grid_opens_its_album_menu_and_deletes_the_collection` failed on the absent image and now reads `Cover of Trips`. Gates: `cargo test -p sortlens-ui --lib` (401), clippy, fmt, `cargo xtask ci` (exit 0), snapshot (outputs unchanged) and `cargo xtask mobile android`/`ios` (exit 0), and `maestro test scripts/maestro/phone-album-menu.yaml` walked the installed simulator build from `Library` through `Album actions` to `Cover of Library` and `6 photos`, and `Close` back to the grid (exit 0); not run: `cargo xtask deny` (the advisory cache's AppleDouble `._RUSTSEC-…` files fail to parse), screenshots (the font-gap baseline) and the on-device pass (both phones `unavailable`). Known deviations: the cover rides the body's first row beside the count rather than the shared 52-point dialog header's band with the title, and it is square where the handoff rounds it 10 points. Files: `crates/ui/src/shell.rs`, this doc and `docs/ROADMAP.md`. Next: M10's independently observed on-device acceptance when a phone is available; until then the phone-side restore path for a verified library backup.

**Previous (2026-12-03, the phone's album menu shows the map of the album's own places).** The finding is
read from the handoff: `grid.tsx` pushes `/places` with the album's `collection_id` or its `folder_ids`
(376–386), `AlbumOverflowMenu.tsx:126–133` sits `Show Map` between `Add Photos` and `Delete Album`, and
`places.tsx:150–215` passes both to `api.getMapImages` and fits the map to what returns, so an album's map
is that album's located photographs and its count, not the library's. The phone's album menu had `Share`,
`Add photos` and the bin's two rows and no `Show Map`, and Places was always the whole library from
wherever the person stood. `UiState.phone_places_scope` (`crates/ui/src/shell.rs`) now holds the clusters
`Show Map` hands over, built once by `phone_scope_clusters` at `PHONE_PLACES_ZOOM` from
`Engine::located()` narrowed by `phone_scope_ids` — only a collection's `collection_id` or a folder's
`folder_ids`, since a memory or keyword grid pushes `/places` with neither (`grid.tsx:376–386`) and gets
the whole library's map;
`phone_album_menu_page` paints `Show Map` (`Icon::Pin`) between `Add photos` and a collection's `Delete
Album`, closes the menu and opens the page on that scope; `phone_places_page` reads the scope or, for
`None`, the whole library, and hands its `located` count to `places_page_body`, whose sentence and
`phone_places_map` now read that count rather than `engine.geotagged()`; and every way out clears it —
`Back`/`Escape`, `Close`, a photograph tapped on the map, a window that widens past the phone, and
`activate_view`'s `Places` (`More`'s row, the palette and the key), so only `Show Map` narrows the page.
`Show Map` joined all six `crates/ui/src/i18n/*.tsv` catalogues. Red first:
`the_phones_album_menu_shows_only_its_scopes_places` failed on the whole library's `3 photos` when
`phone_scope_clusters` leaked, and on the menu's missing `Show Map` when the row was absent; it now walks
the menu's row, the page's `2 photos`, `Brighton, 2 photos`, `Map of 2 photo(s)` and the absent
`33.87S 151.21E`, the page closed back to the grid, the whole-library menu's `3 photos`/`Map of 3
photo(s)` with Sydney back, and `More`'s `Places` row opening all three with no scope held. Gates:
`cargo test -p sortlens-ui --lib` (401 passed), `cargo clippy -p sortlens-ui --all-targets -- -D warnings`,
`cargo fmt --all -- --check`, `cargo xtask ci` (exit 0), `cargo xtask snapshot` (every published output
unchanged) and `cargo xtask deny` (advisories ok, bans ok, licenses ok, sources ok). Not run: `cargo xtask
mobile android` (this Mac's NDK still lacks `aarch64-linux-android-clang`), `cargo xtask screenshots` (the
known `CRAFT_FONTS_DIR` font-gap baseline) and the on-device pass (both physical iPhones report
`unavailable`, so the row is read in the tree the host consumes). Known deviations: the row opens the
album's map but `Back` returns to the grid rather than the album menu the handoff's sheet came from, the
map lists the scope's located photographs where the handoff fits `getMapImages`' returned list, and the
menu's header cover thumbnail remains absent. Files: `crates/ui/src/shell.rs`, the six
`crates/ui/src/i18n/*.tsv` files, this doc and `docs/ROADMAP.md`. Next: M10's independently observed
on-device acceptance, still blocked on a phone this machine can see; the phone-side restore path for a
verified library backup follows while that stays blocked.

**Previous (2026-12-03, M5's phone grid opens on the album hero and its title takes over as it scrolls).** The
finding is read from the handoff, not inferred: `grid.tsx` measures the hero as 38% of the window
(`HERO_HEIGHT`, 56), starts the compact title's fade 150 points above the hero's bottom
(`TITLE_FADE_START`, 57) and finishes it 56 points above it (`TITLE_FADE_END`, 58); `chromeTitleStyle`
(654-683) interpolates one name's opacity from 0 to 1 over that band, and `AlbumHero` (951-1005) paints
the scope's cover behind the name with the count under it. The phone's grid painted neither: a
collection, a folder, a keyword, a memory and the bin each had only the header's small title and the
strip's count, and nothing moved with the photographs. `crates/ui/src/shell.rs` now has
`phone_hero_scope` (memory, collection, non-empty folder, keyword or the rejects bin),
`phone_hero_open` (the phone, `View::Library`, no search, a scope, at least one photograph and no
collapse in hand), `phone_hero_height` (38% of the content area clamped to 140-360),
`phone_hero_fade_start`/`phone_hero_fade_end`/`phone_hero_fade` for the band, `phone_hero_update` to
carry the hand-off with hysteresis (a wheel back to offset 0.5 expands the hero, the fade's end
collapses it, and neither flips at an exact threshold the scroll's own clamp could bounce),
`phone_album_hero` to paint the handoff's cover (the scope's first frame through `thumbnails`, or
`IMG` when no file has a texture yet and a `Cover of {title}` name), the dark plate over its bottom
band, the title at 21 points and the count at 12.5, and `PHONE_HERO_BAND` (56) beside
`HEADER_COUNT_GAP`. The hero is the canvas's first row rather than part of the scroll area, so the
scroll bar and scrubber stay pinned while the cover and its name travel with the photographs. The
header title for a phone scope is now `phone_album_title` (a collection, folder, keyword or memory's
name, or `Rejects` in the bin) instead of `view_word`, and its compact form fades in over
`phone_hero_fade`, named with `accesskit_node_builder` because a label widget publishes its text as
the node's value rather than its name; the whole library, which is not an album, keeps its `Library`
header and paints no hero. `Cover of {title}` joined all six `crates/ui/src/i18n/*.tsv` catalogues.
Red first:
`the_phones_grid_opens_on_the_albums_hero_and_its_title_takes_over_as_it_scrolls` failed on the absent
hero heading (`Trips`), then on the compact title's name after the wheel, and now reads the heading
role, `Cover of Trips`, exactly one `40 photos`, the hero above the first cell, a wheel past the fade's
end (`offset >= phone_hero_fade_end(778.0)`), the hero gone with the compact `Trips` no longer a
heading and one count, then the library's own `Library` header with no `Cover of Library`. Gates:
`cargo test -p sortlens-ui --lib` (400 passed), `cargo test -p sortlens-mobile --lib` (114 passed),
`cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo xtask ci` (exit 0) and
`cargo xtask snapshot` (every published output unchanged). Not run: `cargo xtask mobile android` (this
Mac's NDK still lacks `aarch64-linux-android-clang`), `cargo xtask screenshots` (the known
`CRAFT_FONTS_DIR` font-gap baseline) and the on-device pass (the paired iPhone 15 reports
`unavailable`, so this is the tree the host consumes, not a VoiceOver walk). Files:
`crates/ui/src/shell.rs`, the six `crates/ui/src/i18n/*.tsv` files, this doc and `docs/ROADMAP.md`.
Known deviations: the hero takes 38% of the content area clamped to 140-360 points where the handoff
uses the window's 38% unclamped, the count reads `{n} photos` rather than the reference's `N Items`,
the cover is the first frame in the scope's order rather than a separate hero asset, and `Show Map`
and the cover thumbnail remain absent. Still open: M10's independently observed on-device acceptance.

**Previous (2026-12-03, the phone's recycle bin restores all its rejects and deletes them from its menu).**
`grid.tsx` passes `mode='recycle'` when the scope is the bin and `AlbumOverflowMenu` (85–107) swaps its
album rows for `Restore All` (`arrow-undo-outline`) and the destructive `Delete All` (`trash-outline`),
each disabled at zero; `restoreAll` (550–584) asks `Restore all {n} rejected photos to your library?` and
chunks `batchSetFlag(ids,'unflagged')`, while `deleteAll` (587–620) asks `Permanently delete all {n}
rejected photos from disk?` and chunks `batchDeleteImages`. The phone's bin menu painted only the
collection's rows, so there was no way to clear or delete its rejects. `phone_album_menu_page`
(`crates/ui/src/shell.rs`) now branches on `state.flag_filter == Some(Flag::Reject)`: the header is
`Rejects` with `phone_album_count_text`, the rows are `Restore All` (`Icon::Undo`, 46 in `ALL`, over the
new `assets/icons/undo.svg`) and `Delete All` (`Icon::Trash`), and `Share`/`Add photos`/`Delete Album` are
withheld; the grid keeps its ellipsis in the bin (the bin needs it, `grid.tsx:852–853`) and still withholds
its play control. `Restore All` asks `restore_all_question(total)` (`Restore all {n} photo(s) to your
library?` with its one/other forms), says `The photos stay on disk; this only clears their reject flag.`,
then runs `Engine::flag(&phone_scope_ids(..), Flag::None)` — the cull batch's own write — and leaves
`restored_notice(n)`; `Delete All` runs the same `delete_count` / `DeleteMode::ALL` /
`changed_on_disk_warning` question as the run's Delete over the whole scope and hands it to
`Engine::delete_photos`, so the audit, the batch record, the Trash move or tag and the receipt are the cull
pipeline's own and a refused batch keeps the question up. `dismiss_top_window` steps both questions back to
`Actions` before closing. The six catalogue rows (the two labels, both forms of the restore question, the
delete question and the sentence) are in all six catalogues. Red first:
`the_phones_recycle_bin_restores_and_deletes_all_its_rejects` failed on the bin's missing `Album actions`
and then on the absent rows, and now walks ellipsis → `Rejects`/`3 photos` → `Restore All` → the question
→ cancel → confirm (`Restored 3 photo(s)`, the page closed, the rejects cleared) → `Delete All` → `Tag
only, move nothing` → `Delete` (`Deleted 3 photos`, a receipt, the files still on disk), with the grid's
play control withheld throughout. Gates: `cargo test -p sortlens-ui --lib` (399 passed), `cargo fmt --all
-- --check` and `cargo xtask ci` (exit 0); no device or simulator walk this tick. Known deviations: the
restore question reads `Restore all {n} photo(s) to your library?` and the delete question `Delete all
rejects?` where the handoff names rejected photos, the receipt is the shell's `Restored {n} photo(s)`/
`Deleted {n} photos` rather than the handoff's alert text, and `Delete All` offers the tag-only mode the
reference lacks. Still open: the album hero's header, `Show Map` and the cover thumbnail. The previous
entry follows.

**Previous (2026-12-03, the phone's grid opens its album's own menu and deletes a collection from it).**
`grid.tsx` gives the chrome's trailing edge a second glyph beside the play control (779–786, drawn while
`!selectionMode`) whose press opens `AlbumOverflowMenu` (`src/components/AlbumOverflowMenu.tsx`): a header
naming the album with its count, then the rows `Share`, `Add Photos` and `Show Map`, with a destructive
`Delete Album` for a collection and `Restore All`/`Delete All` in the recycle bin; `onShareAlbum`
(357–367) shares the first frame only, `onAddPhotos` (369–374) only says `From Library, tap Select, choose
photos, then Collection to put them here.`, and `onDeleteAlbum` (386–408) asks
`Delete “{title}”? Photos will stay in your library.` with `Cancel`/`Delete`, deletes the collection and
calls `router.back()`. The phone's grid had the play control and the run's own overflow, but no menu for
the scope itself, so a collection could only be deleted from the desktop's multi-row menu. `top_bar`
(`crates/ui/src/shell.rs`) now paints `Album actions` (`Icon::Ellipsis`, 45 in `ALL`, over the new
`assets/icons/ellipsis.svg`) beside the play control while the grid holds photographs, no selection is up
and the scope is not the rejects bin; `phone_album_menu_page` paints the handoff's page and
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
(`Trips`, `2 photos`) → `Share` (the scope's ids to the sheet, menu closed) → `Add photos` (the sentence,
menu up) → `Delete Album` → the question → `Delete` → the set gone, the three photos in the library and
Albums up. Gates: `cargo test -p sortlens-ui --lib` (398 passed), `cargo clippy -p sortlens-ui
--all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo xtask ci` and `cargo xtask deny` (exit
0, the lock untouched). No device or simulator walk this tick: the installed simulator build predates the
menu, so the shell test is the only witness. Known deviations: the header has no cover thumbnail, `Share`
carries the whole scope where the handoff shares its first frame, `Add photos` is the sentence rather than
an alert, the delete lands on Albums rather than the screen the album was opened from, and the destructive
row is not tinted. Still open: the album hero's compressed header, the menu's `Show Map` (which needs a
collection-scoped places read), the recycle bin's `Restore All`/`Delete All` rows and a Maestro flow for
this menu. The previous entry follows.

**Previous (2026-12-03, the phone's grid plays the reference's slideshow, and a tap ends it).** `grid.tsx`
puts the slideshow's play control on the chrome's trailing edge (770–775), offers it only while
`displayImages` is non-empty and no selection is up (695–728, 762–768), and `playSlideshow` (352–356) opens
`/viewer` on `displayImages[0]` with `slideshow: '1'`; `viewer.tsx` starts the chrome down (675, 682), holds
each still for `DEFAULT_SLIDESHOW_STILL_MS` (3000 ms in `slideshowPrefs.ts`) and advances with
`(index + 1) % ids.length` (982–1051), while `toggleChrome` turns the show off on a tap (802–808) and
`pinchEnabled`/`doubleTapEnabled` stand down while it runs. The phone's grid had no such control and its
viewer no clock. `top_bar` (`crates/ui/src/shell.rs`) now paints `Play slideshow` beside the `Select` pill
while the grid holds photographs, no selection is up and the scope is not the rejects bin;
`phone_play_slideshow` opens the order's first frame, hides the chrome and arms `PHONE_SLIDE_SECONDS = 3.0`.
`photo_view` advances before it reads the frame, wraps to the first at the end, keeps the strips down and
repaints on the interval; `photo_page`, `open_detail` and `photo_close_to_grid` restart or clear the show, a
tap on the picture stops it and brings the strips back, and the pinch/double-tap gesture stands down while
it runs. `Icon::Play` (44 in `ALL`) over the new `assets/icons/play.svg`, and the row `Play slideshow` is in
all six catalogues. Red first: `the_phones_grid_plays_a_slideshow_from_its_first_frame` failed on the
grid's missing `Play slideshow`, then on the memory's dropped `2 photos` when the control was first drawn
in the canvas header (it moved to the top bar for that reason), and now walks selection-off → play → first
frame with the strips down → 4 s, 8 s and 12 s frames (advance, advance, wrap) → tap stop → 18 s (stopped,
strips hidden). `scripts/maestro/phone-slideshow.yaml` walks the same road on the booted iPhone 17
simulator and is green: `Play slideshow` → `Preview of.*` with no `Back to the grid` → a tap → `1 of 6`
with the strips up and the filmstrip back → `Back to the grid` → `Library`. Gates: `cargo test -p
sortlens-ui --lib` (397 passed), `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, `cargo fmt
--all -- --check`, `cargo xtask ci` and `cargo xtask deny` (exit 0, the lock untouched). Both physical
phones still report `unavailable`. Known deviations: the show starts from the order's first frame with no
selection, and the three-second interval is a constant rather than a stored preference. Still open: the
overflow menu beside the play control (781–800) and the album hero's compressed header. The previous
entry follows.

**Previous (2026-12-03, the phone's Collections header makes a set through the page's own name field).**
`(tabs)/albums.tsx` (267–290) puts `+ New Collection` in the Collections section and asks for the name with
`Alert.prompt` under "Collections group photos that are already in your library." with `Cancel`/`Create`,
then calls `api.createCollection` and opens `/grid` on it; the phone's page had the list but no way to add
to it, and the desktop's `+ New collection` row names one itself and starts an inline rename, which on a
phone is a second page over the field. `albums_page_body` (`crates/ui/src/shell.rs`) now puts the row
`+ New Collection…` (`Icon::FolderPlus`) between the `Collections` heading and its rows, and the row's
place becomes `new_collection_body` — a full-width `Name` field that takes the caret, the handoff's
sentence beneath it, and `Create`/`Cancel` reachable by name, with Enter as `Create` — while
`UiState.phone_new_collection` holds the name. `Create` calls the same `Engine::create_collection` the
desktop row calls, stands every other scope down and opens the new set's empty grid under `Sort::Natural`,
says `Created {name}` and closes; an empty name is the engine's refusal `a collection needs a name` and
keeps the form up; `Cancel` and Escape put it away, and any road off the page drops it. Both rows are in
all six catalogues. Red first: `the_phones_albums_page_asks_for_a_name_and_creates_a_collection` failed on
the creating frame still painting the page it was given (the grid is the next frame), then on the list row
reading `Trips, 0` rather than `Trips, 0 photos`, and now walks row → form → refused empty `Create` →
typed name → Enter → created and open → `Cancel` → Escape → Escape. Gates: `cargo test -p sortlens-ui
--lib` (396 passed), `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all --
--check`, `cargo xtask ci` (exit 0) and `cargo xtask deny` (exit 0, the lock is untouched). Not run:
`cargo xtask mobile android` (no `aarch64-linux-android-clang`), `cargo xtask screenshots` (the known
`⌘K` font gap) and any device or simulator walk (both physical phones are `unavailable`; the booted
iPhone 17's installed fixtures raise no memory yet). Next: the simulator interaction pass continued to For
You itself and the remaining M5 chrome (the grid's play button and overflow, the album hero's compressed
header); the server-only `New Album`, `Upload` and `Auto-upload` rows wait on M8.

**Previous (2026-12-03): the memory's grid carries the reference's pushed-route back (M5).** `grid.tsx` tops a
pushed grid with a back pill to the screen that pushed it (`back_title: 'For You'` from
`(tabs)/for-you.tsx:255` and `router.back()` at 733–742); the phone's memory grid had only the bar and
`All Photos`, both of which go back to the *library*. The header now paints `‹ For You` on a line of its
own while a memory is in effect (`crates/ui/src/shell.rs`, the `canvas` header; `chevron-left` in
`crates/ui/src/icons.rs` and `assets/icons/chevron-left.svg`; the row `Back to For You` in all six
catalogues), and it puts the memory away and lands on `View::ForYou`. Beside the title on a 402-point
canvas the pill took the room the memory's count was measured against and the count stepped aside, so it
rides its own line: the same test failed on `2 photos` leaving the tree before the move. Gates:
`cargo test -p sortlens-ui --lib` (395 passed), `cargo clippy -p sortlens-ui --all-targets -- -D warnings`,
`cargo fmt --all -- --check`, `cargo xtask ci` (exit 0) and `cargo xtask deny` (exit 0, the lock is
untouched). No device or simulator walk this tick: both physical phones are `unavailable`, and the last
installed walk (above) predates this pill, so the shell test is the only witness for the control. Next: the
simulator interaction pass continued to For You itself (the installed fixtures raise no memory yet) and
the remaining M5 screens.

**Previous (2026-12-03): the phone's For You memory opens its grid, and the simulator walk is green.** The
memory card now scopes the phone's grid to the memory's own ids under its own name, with pull-to-refresh
and `Load more photos` standing down and the bar, `All Photos`, the Albums rows, `activate_view` and
`apply_source` putting it away (`crates/ui/src/shell.rs`, `phone_memory`), and
`scripts/maestro/phone-viewer.yaml` walks the viewer on the booted iPhone 17 to green. Seen but not fixed
on the way: a tap on the picture while the strips are up hides them and the second tap does not always
bring them back inside the viewer's three-second timer, which the flow now steps around rather than
asserts on. Next: the simulator interaction pass continued to For You itself (the installed fixtures raise
no memory yet), the reference's pushed-route back button for a memory, and the remaining M5 screens; both
physical phones are `unavailable`. The previous entry follows.

**Previous (2026-12-03): the yanked `pin-project-lite` entry is bumped (CI).** `Cargo.lock` held
`pin-project-lite 0.2.18`, which crates.io reports yanked; `cargo update -p pin-project-lite` moved only
that entry and its checksum to 0.2.19. With the refreshed index and the old lock restored,
`cargo xtask deny` printed `error[yanked]`/`advisories FAILED`; on 0.2.19 it answers all four checks ok.
Next: the simulator interaction pass on the booted iPhone 17 simulator; both physical phones are
`unavailable`.

**Previous (2026-12-03): the iOS release-workflow test reads a Windows checkout (CI).** The `ci
(windows-latest)` red was the release-workflow test searching the workflow's `include_str!` bytes for LF
job headers that a CRLF checkout does not contain; `release_workflow_jobs` (`xtask/src/ios.rs`) now settles
the line ending before reading the iOS and publish jobs, and
`the_release_workflow_reads_with_windows_line_endings` failed on `the release workflow has an iOS job`
before the change and passes after.

**Previous (2026-12-03): the square grid at rest stops asking egui to discard its frame (CI).** The
pull-to-refresh tick left one unconditional `request_discard` in `square_grid`; a square grid no finger
touched asked egui for a second layout pass on every frame, and three in a row makes egui paint its
`PERF WARNING` into the frame, which is why CI's `screenshots` job compared `library-square-charcoal`
and `library-square-paper` against a banner (Diff 12684 and 1410) and why a phone in the square layout
paid a second pass for every idle frame. The call was the pull's, and `phone_pull_update` already reads
the offset `square_grid` set on the same pass, so the call is gone rather than gated. Red first:
`the_phones_square_grid_at_rest_asks_for_no_second_pass` panicked with `["a phone grid read its
frame"]` on the second idle frame and passes now; the pull and range tests still pass without the
discard. Gates: `cargo test -p sortlens-ui --lib` (395), the `screenshots` test
`library_grid_paints_both_layouts_in_both_themes` (the banner is gone; this Mac's known `⌘K` font gap
leaves 105–302 pixels on the four library scenes, so the green baseline is CI's), `cargo xtask ci`
(exit 0), `cargo xtask mobile ios` (exit 0) and `cargo xtask deny` (advisories ok, exit 0). Files:
`crates/ui/src/shell.rs`, `docs/MOBILE_PLAN.md`, `docs/ROADMAP.md`. The previous run's other two reds —
`ci (windows-latest)`'s `ios::tests::the_release_workflow_packs_and_attaches_the_ios_bundle` (the
one-space `ios:` block read against a CRLF checkout) and the `deny` job's yanked `pin-project-lite`
report — stay named here for the next red-trunk tick if this push still shows them. Next: the
independently observed on-device acceptance pass; this machine has Xcode 27.2, a booted iPhone 17
simulator, the Android NDK 26.3, `adb` and Maestro, so the simulator interaction pass is the next
slice, while both physical phones still report `unavailable`.

**Previous (2026-12-03): the run's `Delete` asks its own question and answers through the cull batch's executor (M2).**
The selection page's overflow now carries `Delete` above `Cancel` in both scopes; the row opens a page naming the
run's count, the two modes and the changed-on-disk warning, and only its `Delete` answer calls
`Engine::delete_photos`, the executor a cull batch uses, so the audit, the Rejects flag and the receipt's `Restore`
are one path. `Cancel` and back return to the actions with the run and its files untouched, and a refused batch
keeps the run and says why. Its next slice is the independently observed on-device acceptance pass (it needs the
owner, an unlocked paired phone and the identity).
**Previous (2026-12-03): the viewer's frame and the run share through the system's own sheet (M2).** The viewer's
overflow is now three rows — `Share`, `Info`, `Export…` — and the selection page's `Share` leads its actions; both
hand over the library's own file, one sheet for the whole run, with a frame whose file is gone counted rather than
claimed, and the iOS host's `sortlens_mobile_share_files` bridge presents a `UIActivityViewController` while every
other host says sharing is unavailable. Its next slice was `Delete`'s cull receipt path, which lands above and
leaves the independently observed on-device acceptance pass.
**Previous (2026-12-02): the phone's Library grid has pull-to-refresh (M10).** A straight pull down from the
top of the grid raises a spoken `Pull to reload` capsule, turns it into `Release to reload` at 64 points, and
the lift asks the host to re-read the library; a grid scrolled away from its top is scrolling, not refreshing,
and the host now rescans the app's own folders even when Photos has nothing to say. Its next slice is the
independently observed on-device acceptance pass (it needs the owner, an unlocked paired phone and the identity).

**Previous (2026-12-02): the iOS device build is a release package, not a folder (M10).** `cargo xtask ios
device` clears any signature and provisioning profile an earlier owner pass left in the bundle, links the fresh
one and packs it into `sortlens-<version>-ios-unsigned.ipa` beside it, and `docs/RELEASE.md` and the release
workflow's new `ios` job publish that package with no Apple identity. Its next slice is the independently
observed on-device acceptance pass (it needs the owner, an unlocked paired phone and the identity).

**Previous (2026-12-02): the phone's backup and restore landed (M10).** `apps/sortlens-mobile/src/backup.rs`
writes a stamped archive into the phone's own backup folder and restores the newest one into a fresh
`Restored <stamp>` folder beside it, never into the open catalog; the phone's `Backup` page opens from
Settings' `Back up library…` row. The next slice is M10's repeatable signing/device testing and release
packaging (or the on-device acceptance pass when a phone is available).

**Priority (owner decision, 2026-11-29, now complete): the phone's photo viewer comes before the remaining dialog pages.**
Decision 6 above is the direction: keep the browsing shell, replace the viewing surface. Take the viewer in
slices that each land with a test — **(1) done 2026-11-29** — opening a photo on a phone stands the shell's bars down and
fits the photograph inside the safe area on a black field (the M2 progress above); **(2) done 2026-11-29** —
one tap reveals a translucent top strip (back, `3 of 412`, overflow) and a bottom filmstrip, both auto-hiding
after three seconds, with back/dismiss returning to the grid and the selection kept (the M2 progress above);
**(3) done 2026-11-29** — the Info sheet carries the facts, keywords, suggestions and histogram the footer
used to paint, reached from the viewer's overflow (the M2 progress above); **(4) done 2026-11-29** — the
swipe review's keep/reject/skip/undo row draws over the photo, with an in-row undo that takes back the last
staged decision and returns to its frame, and the session's actions behind `More` (the M2 progress above);
**(5) done 2026-11-29** — the photograph zooms to the handoff's 3× on a double tap and up to 6× under a pinch,
pans only where it is larger than the field, and opens fitted on every frame change (the M2 progress above);
**(6) done 2026-11-29** — a horizontal swipe pages, a downward drag or the system back (iOS's left-edge pan,
Android's back key as Escape) dismisses to the grid, the viewer's top layer closes before the photograph, and a
zoomed picture pans instead (the M2 progress above); **(7) done 2026-11-30** — a held finger or the bar's
`Select` starts a run, a tap ticks or unticks, a drag from the hold paints the range to the cell
under the finger (and rubs it out when it started on a ticked cell), the bar counts it and exports
it, `Cancel`, Escape or the system back drops it, and the bar's ellipsis opens the run's own page
(Favorite/Unfavorite, Add to Collection, Restore in the Rejects scope, and Share to the system's sheet through
    the host), which unwinds before the
run, and a finger resting in the grid's top or bottom 88 points keeps the view moving under it (the
M2 progress above). **(8) done 2026-11-29** — an open
page stands the shell's bar, docks and grid out of the accessibility tree and answers Escape/the host's back
itself, so nothing behind it is reachable (the M2 progress above). **(9) done 2026-11-30** — the top
strip names the photograph under the position, as the handoff's `viewerChromeLabels` does: the local
gazetteer's place and a today/yesterday/date stamp when the file has GPS, or the date and time when it
has none (the M2 progress above). **(10) done 2026-11-30** — that date-or-place line is the handoff's
Info pill: a tap opens the same Info sheet `More` does, from the words a screen reader already reads
(the M2 progress above). **(11) done 2026-11-30** — the two-to-six-day window names the weekday from
the six catalogues rather than printing the bare date, matching `viewerChromeLabels` (the M2 progress
above). **(12) done 2026-12-02** — a phone that turns keeps the viewer rather than becoming the
desktop panel, and its chrome takes the handoff’s `fitLandscapeChrome`: the corner control and the
filmstrip shrink with the window’s short edge until both bands and a readable date line fit (the
newest M2 progress above). **The album hierarchy's audit landed
2026-11-29** — `(tabs)/albums.tsx` is server-backed, and its album detail is the grid scoped by a folder or
collection — and its local half now ships as the phone's `Albums` page (M0 and M5 above). **The search
tab's audit landed 2026-11-29** — `search.tsx` is server-backed, and the phone now ships its Recents page
and results count (M0 and M5 above). **The For You tab's audit landed 2026-11-29** —
`for-you.tsx` is a server-backed card feed over the Mac's tags and faces, and the phone now ships the
feed's cards, floors, subtitle and empty sentence (M0 and M5 above). **The places screen's audit landed
2026-11-29** — `places.tsx` is a server map whose clustering is screen-space, and the phone now ships its
places as rows, the same clusters read instead of pinned (M0 and M5 above). **The stats screen's audit
landed 2026-11-29** — `stats.tsx` is the Mac's server dashboard, and the phone now ships its overview,
highlights and distributions as cards read from the local catalog (M0 and M5 above). **The album page's
Keywords section landed 2026-11-29** — the chips the handoff asks its server for, read instead from the
engine's own vocabulary, capped at the handoff's forty, each opening the grid scoped to its tag (M0 and M5
above). **The album page's `Utilities` rows landed 2026-11-29** — the handoff's Stats, Swipe, Favorites,
Recents, Picks and Recycling Bin as the app's `Insights`, `Cull`, `Rated`, `Recents`, `Picks` and
`Rejects` (M0 and M5 above). **The album page's `Media Types` rows landed 2026-11-30** — the
handoff's Photos, RAW and Videos as the engine's three `MediaKind`s, each row counting the local
catalog and opening the grid with that kind as its only filter (M0 and M5 above). **The People &
Places and login audits landed 2026-11-30** (M0 above): the album page's `People` row cannot be
backed — the list is server face groups and `crates/engine`/`crates/core` have no faces — and
`login.tsx` is a username/password gate over the handoff's plaintext server, so neither ships before
M8. **The timeline's four zoom levels landed 2026-11-30** (M4) — the phone Library's four chips,
the `years`/`months`/`days` date buckets with the handoff's 36-point headings and `<n> item(s)`
subtitles, and `All` still the flat grid and the default (the M4 progress above); the pinch's column
ladder — the ladder half of that same M4 step — landed the same day. **M4's position scrubber landed 2026-11-30** (the M4 progress above): the 36-point thumb,
`HIDE_MS`, the `1,234 / 5,678` caption with its date and the two edge labels, with its own tests.
**M4's live rubber band and its scroll re-anchor landed 2026-11-30** (the last M4 progress entry):
the grid paints at the handoff's clamped 0.78–1.28 live scale about its centre, eases back to its
own size over 350 ms, and a committed column step re-scrolls by the photograph that was at the top
instead of by the old pixel offset. **M4's implementation is complete; next is the on-device M4
pass** over the grid, the four levels, the pinch and the scrubber. The month and day titles now have
their rows in all six catalogues, so no translation is a prerequisite. **M6's review session landed
2026-11-30** (the M6 progress above): the batch page asks a second time before it moves a reject to
the Trash, and a review restored from a previous run opens on the frame it stopped at. **M6's stats
half landed the same day** (the M6 progress above): the Stats page's `Review progress` card counts
the distinct photographs that carry a rating, a flag or a label, from the catalog itself, with the
reference's kept/rejected bar and its four mini figures; a skip still writes nothing, so the skipped
share remains the recorded gap. Next is the on-device M4/M6 pass. The server client and its login and
People screens follow M8's transport and credential storage, not before it.
**The bar's destinations are the handoff's row (2026-11-30, M2):** Library, For You, Albums and
Search now share the thumb row, and `More` keeps the five views the row leaves out. Albums and Search are
screens that stand the bar down, not the reference's persistent tab strip, and both read the local
catalog. **M7's map canvas landed 2026-11-30** (the M7 progress above): the Places page now opens on
the shipped land with one pin per place, credited and offline, and a pin opens that place's photographs.
**Its camera landed the same day** (the camera progress above): the canvas pans with the finger, pinches
deeper, and `Show all places` returns to the fitted view. **Its screen-space clustering landed the same
day** (the clustering progress above): the pins are the handoff's 75-point cells, capped at 80 densest
first and regrouped as the camera moves, and a pin holding more than one place opens the handoff's
cluster sheet under the map. **Its style menu and consent-gated online tiles landed 2026-11-30** (the
style-menu progress above): the top-right stack now has the handoff's style control, an online style asks
before a tile is fetched, `Not now` leaves the credited offline land untouched, `Use online map` draws
OpenFreeMap through the host's wgpu renderer and prints and announces the map's own attribution, and the
credit always names the frame that was drawn. **M7's failed-map sentence and Retry landed 2026-11-30**
(the failure progress above): a frame that cannot draw OpenFreeMap keeps the credited land, says why under
it, and offers a 44-point Retry that rebuilds the map at its last camera. **M8's credential storage landed 2026-12-01** (the M8 progress
above): the phone's paired bearer token lives in the iOS Keychain, with a 0600 fallback file on a host
whose bridge has not landed, and a token an older build wrote into `config.toml` is moved there and
cleared. **M8's pairing material landed 2026-12-01** (an M8 progress above): the code and token
now draw from the operating system's CSPRNG, a failing source refuses to pair, and the code compare no
longer stops at the first wrong digit. **M8's transport and server identity landed 2026-12-01** (the
newest M8 progress above): a `--tls` server mints one P-256 identity beside the library, prints its
SHA-256, and serves TLS 1.3, and the shared client refuses any certificate but the pinned one before a
request is written; loopback plain HTTP remains the default, and a LAN bind serves that identity
itself. **The phone's half of M8 landed 2026-12-01** (an M8 progress above): the pairing form takes the printed fingerprint, the platform vault stores it beside the
token, and `DesktopLink` is TLS-only once it holds one, for pairing, the connection test and every upload.
**M8's re-pairing revocation landed 2026-12-01** (the newest M8 progress above): the phone pairs with a
random installation id, and the server drops that installation's previous token before it answers, so
pairing again replaces the old credential instead of leaving it valid; other installations keep their
rows. **M8's deployment limits landed 2026-12-01** (the newest M8 progress above): a `--bind lan` start
serves the pinned TLS identity unless `--allow-plaintext-lan` asks for plain HTTP by name, and every start
prints one `deployment` line naming what it exposes, so a phone never reads a LAN link as an Internet one.
**M8's discovery landed 2026-12-01** (the newest M8 progress above): a `--announce` desktop sends one UDP
beacon on port 51827 carrying its name, served port and pinned digest, and the pairing form lists what it heard
and fills the address, port and fingerprint from one tap; the beacon carries no token, path or file name and is
never a credential. **M8's reconnect landed 2026-12-01** (the newest M8 progress above): a send run that loses
its desktop waits (four more tries, 500 ms doubling to 8 s), retries the same photograph under the same transfer
id so the upload resumes from the server's received count, paints which attempt it is waiting for, and only then
ends the run with one reason; a certificate that is not the pinned one is still refused at once, never retried.
**M8's remote paging landed 2026-12-02** (the newest M8 progress above): a paired phone now reads the desktop's
catalogue a page at a time — `library.page` under the token's `read` scope, the rows a grid needs, the whole
filtered total beside them, one worker thread and one read at a time — and a refusal is a sentence rather than an
empty library. **M8's remote browse screen landed 2026-12-02**: `More` opens the paired desktop's rows as a
screen with the phone's own library as its way back, the desktop's host:port as its source, a two-column grid
whose cells ask for `GET /thumb/<id>/<edge>` only while they are painted, and bounded caches on both sides of the
wire (64 rows of bytes, 64 textures, 128 queued requests, all FIFO); reading, refusal and empty pages are
sentences, `Load more photos` is a page request, and back keeps the page for the next visit. **M8's remote viewer
landed 2026-12-02**: a cell's tap opens the phone's black field onto a bounded 1024-edge preview read over the
same pinned wire, the strip names the file, `Paired with <host>:<port>` and `{position} of {total}` against the
desktop's whole filtered library, a refusal is a sentence that does not close the photograph, and back returns to
the shelf page kept underneath. **M8's remote source landed 2026-12-02**: the paired desktop is one of the phone bar's sources. A
paired phone grows a `Desktop` tab (absent, not disabled, when no token is held) beside `Library`,
`For You`, `Albums` and `Search`; choosing it opens the shelf with the bar still up, its own tab painted
chosen, and the system back or a local destination leaving the rows and returning to the phone's own
library. Coming back to a held page asks the host for nothing, so the rows the person left are the rows
they return to, and the page's first unanswered frame says it is being read instead of calling the
desktop empty. `More`'s `Desktop library` row opens the same source. What M8 still lacks is the DNS/NAT
behaviour and the on-device pass. **The grid's query and layout reached the source on 2026-12-02** (the
newest M8 progress above): `library.page` now carries the portable half of the grid's `Filter` and its
`Sort` (never the phone's root, folder, collection or ids), a held page is re-read when the question
changes, and the shelf packs by the phone's square ladder or the grid's justified rows instead of a fixed
two columns. **M8's named second-network route landed 2026-12-02** (the newest M8 progress above):
every transport resolves the typed host and walks each address the system returns, a name that does
not resolve says "the desktop's name … could not be found on this network" instead of a resolver
refusal, and the pinned digest — never the name — still decides trust, so a VPN or tailnet address
works while the handoff's `tailscale serve` TLS-termination route is recorded as incompatible with
pinning rather than adopted; NAT traversal without a VPN is not implemented, and the duplicate
discovery row the 2026-12-02 dedupe progress above removed is fixed. M10's migration and rollback rung is
half landed: the settings upgrade path and its rollback copy are measured and the copy no longer keeps the
adopted token or pin (the newest M10 progress entry above). The independent export exists as the
desktop's verified one-file library backup; the phone paints its two shared rows but its host refuses them, so a
phone-side export/restore that keeps the desktop's restore-into-a-separate-folder safety is still open. After that: M10's
signing/release packaging and an independently observed acceptance pass. The feature-comparison claim
check landed 2026-12-02 (the newest progress entry above: 12 claims backed, 2 partial, 5 unsupported and 2
honest absences, recorded as the handoff's claim rather than this build's parity), and the reversible
local-data clear (the reference's `clearLocalAppData` key list) landed the same day. M9's write surface is
closed except for its on-device evidence: a change the desktop cannot take is held in a queue that survives
the process and is flushed when the desktop answers (the held-write progress entry above). Background sending
and Android's Keystore bridge follow only after their host decisions — there is no Java/Kotlin layer in this
repo to land a JNI bridge in.
Still owed inside M4/M6/M7 is the on-device pass. Today `xcrun devicectl list devices` reports both
physical iPhones `unavailable`, so the pass still needs a person and an unlocked phone, and no tick has
taken it. `cargo xtask mobile android` also passed once
`ANDROID_NDK_HOME` named the installed NDK 26.3, so M7's "unversioned clang" gap was a missing
environment variable, not a missing toolchain.
The M0 Library-tab `TimelineGallery` audit, the language-radios wrap and the page modality all landed
2026-11-29 (the M2 progress and M0 above).
The dialog work's own harness (`phone_frame`/`phone_click` and the page-tree tests) is how each viewer
slice is pinned. Nothing here changes the desktop window. The viewer's slices are matched against the now-readable
`ios-app/app/viewer.tsx` — 8 points of tap slop, the 260 ms chrome delay, glass chrome, the relative-date
title, the filmstrip and the zoom's `doubleTapScale`/`maxScale` — and against the gallery's 220-point
`destY` dismissal, and, for (4), against `ios-app/app/swipe.tsx`'s four-button row and undo, rather than
against screenshots. The way in is settled with (1): a phone opens a photograph on one tap, and a
desktop keeps select-then-double-click. (7) starts a multi-photo run from a held finger or the bar's
`Select`, and a finger that keeps moving paints the range to the cell under it, inside the mode too
after the handoff's shorter 120 ms hold; the run's ellipsis now opens its own page, and a resting
finger in either 88-point edge band keeps the view moving under the run. The handoff folder now reads, so
M0 is no longer blocked on access: the audits of `PhotoInfoSheet.tsx`, `swipe.tsx` and the album/folder
`grid.tsx` route are in M0 above, the grid's selection semantics are in (7) here, and the Library tab's
`TimelineGallery` and `(tabs)/albums.tsx` are now audited there too, and the search tab joined them on
2026-11-29, and the places screen and stats joined them with their phone pages the same day; the album
page's Keywords chips, `Utilities` rows and `Media Types` rows landed 2026-11-29/30 (M5 above), the
People & Places screen and login were audited 2026-11-30 and wait on M8, and the album page's other
server-only sections and the server client follow it.

1. Get access to the handoff folder and do M0. In parallel only with that dependency, M1's reproducible host and safe launch are valid foundation work. Verify current files and devices first; keep the existing uncommitted `entry.rs` change and any other agent's edits intact.
   **Next (2026-11-29, after the M1 launch report):** the handoff folder still returns `ls: ~/Documents/sortlens-mac-handoff-20260504-190347-main: Operation not permitted` (macOS EPERM from macOS TCC; Python's `os.listdir` reports `[Errno 1] Operation not permitted`), so M0 remains blocked and its parity matrix stays unwritten. Done so far: (a) **the controls are in the iOS accessibility tree**; (b) **the phone's bottom bar is a fingertip row**; (c) **Search is its own phone screen**; (d) **`More`'s rows are in the iOS accessibility tree** (the M2 progress above). Next, in order: (e) the rest of M3 — **done 2026-11-28:** cancel a running export (M3 progress above); **done 2026-11-28:** the library-change observer and its `Reload library` row (M3 progress above); **done 2026-11-28:** the reload removes the previews of photos the library no longer holds, and says how many (M3 progress above); next drop a root whose directory vanished (the reinstall moved the container and left a dead one in the index) — **done 2026-11-28:** a photo that appears below the page seam is read by the newest page (M3 progress above); **done 2026-11-28:** a video is a photo the grid can show — its poster frame is one JPEG derivative, counted in the page and painted under its name (M3 progress above); **done 2026-11-28:** an import counts only the derivatives it wrote and finishes on a photo it cannot deliver, and the HEIC probe came back upright — the suspected sideways-portrait defect did not reproduce (M3 progress above); **done 2026-11-29:** the `UIFileSharingEnabled` folder is visible on a fresh install; a return scans a folder whose stamp moved, and a relaunch after termination reads the saved stamps (M3 progress above), with the guide keeping the door open (RAW waits for a disposable DNG); (f) **done 2026-11-28** — the page cursor survives a relaunch (`photos_page.rs`), and paging is now a key rather than an offset: the bridge sorts the library into one explicit (capture time, local identifier) order and resumes strictly after the photo the last page attempted, so a library edited between pages moves nothing across the seam (M3 progress above); (g) **done 2026-11-30:** the Albums tab opens the M5 page, which is why it waited until the page existed; (h) **done 2026-11-29:** the phone follows the OS's own light/dark setting — `theme = "system"` is the default, the iOS host hands in a style reader and wakes the app on a trait change, and Settings offers `Match phone appearance` where the host can read it (M2 progress above); **(i) next:** make the Settings dialog walkable on iOS — it is an egui `Window`, which `accesskit_ios` publishes as one leaf, so none of its rows (this one included) reaches VoiceOver or Maestro; paint it as an anchored area on the phone the way the bell's history was, and pin the tree with a test. VoiceOver's own reading order on a real device is still M10's acceptance pass.
   **2026-11-29 (M1, scene reporting):** the handoff folder still answers `ls:
   ~/Documents/sortlens-mac-handoff-20260504-190347-main: Operation not permitted` (macOS TCC EPERM), so M0
   remains blocked and its parity matrix stays unwritten. The launch report now carries the scene: the
   delegate's activation count is written as `foreground`, and entering the background writes
   `background` with the last count answered, so a resume is visible in the report and not only in a
   frame (M1 progress above). That closes the named next independent M1 item. What remains of M1 is the
   real-device path: the paired iPhone 15 is `unavailable`, and installing over the owner's device app
   still needs the bundle-identity and signing decision (M10). The named M3 slice — a limited selection
   that reaches past the newest page — also needs a usable device: the simulator's `simctl privacy` has no
   `photos-limited` service (only `photos` and `photos-add`). Next: keep M0 blocked and take M2's next
   phone-first screen gap, or M3's remaining local-library cases that the simulator can prove. Other gates
   this tick: 66 mobile tests, 72 xtask tests plus the vendored-winit test, `cargo xtask ci`,
   `cargo xtask mobile` for both phone targets, fmt, and a real simulator rebuild/install/launch with a
   Settings-and-return round trip.
   **2026-11-29 (M2, phone appearance):** the handoff folder still answers `ls:
   ~/Documents/sortlens-mac-handoff-20260504-190347-main: Operation not permitted` (macOS TCC EPERM), so M0
   remains blocked and its parity matrix stays unwritten. The phone now follows the OS's light/dark setting:
   `theme = "system"` is the default, the iOS host hands in a style reader and wakes the app on a trait
   change, a chosen preset still outranks the OS, and Settings offers `Match phone appearance` where the host
   can read it (M2 progress above). Tests and gates this tick: 72 mobile, 308 shell and 73 xtask tests,
   clippy `-D warnings`, fmt, both clang syntax checks and `cargo xtask mobile` for both phone targets, then
   a real simulator rebuild/install/launch whose live `simctl ui booted appearance` switches re-themed the
   frame. Settings was the next item and is done (M2 progress above): the phone paints it as a page whose rows
   are elements of their own, pinned by `the_phones_settings_page_reaches_the_ios_accessibility_tree`.
   **2026-11-29 (M2, four more pages):** the handoff folder still answers `ls:
   ~/Documents/sortlens-mac-handoff-20260504-190347-main: Operation not permitted` (macOS TCC EPERM), so M0
   remains blocked and its parity matrix stays unwritten; this tick did not invent one. About, the quit guard,
   Library health and Recent changes now paint through the shared `dialog_page` on a narrow screen, so their
   `Check library`, `Keep working`, `Quit anyway` and `Export report…` rows and the header's `Close` are
   elements the iOS tree reaches (M2 progress above). The next tickets in order: (i) the four dialogs that are
   still windows and still one leaf each — Export, Apply, the shortcut editor and the confirm-style dialogs
   (`deleted_dialog`, `empty_bin_dialog`, `rename_dialog`, `similar_delete_dialog`, `confirm_action_dialog`,
   `tag_edit_dialog`, `shortcuts_dialog`, `suggest_dialog`, `receipt_dialog`, `summary_dialog`,
   `move_receipt_dialog`) — give each the same page and body split; (ii) make the open page modal in the tree so
   the bar and the grid behind it stop being reachable; (iii) wrap the language radios, which still run off the
   page's right edge on one row; (iv) the phone's VoiceOver reading order and a real-device pass, which stay
   M10's. Anything M0 needs still waits on access to the handoff folder.
   **2026-11-29 (M2, Export and Apply are pages):** the handoff folder still answers `ls:
   ~/Documents/sortlens-mac-handoff-20260504-190347-main: Operation not permitted` (macOS TCC EPERM), so M0
   remains blocked and its parity matrix stays unwritten; this tick did not invent one. Export, its finished
   receipt and Apply now paint through the shared `dialog_page` on a narrow screen, each with one body its
   desktop window also paints, so the format chips, `Choose folder…`, the delete modes, `Cancel` and the
   header's `Close` are elements the iOS tree reaches (M2 progress above). The next tickets in order: (i) the
   remaining windows — the shortcut editor, Rename, Tag edit, the cull summary, the receipt, the suggest sheet
   and the move receipt — each needs the same page/body split; (ii) make the open page modal in the tree so the
   bar and the grid behind it stop being reachable; (iii) wrap the language radios, which still run off the
   page's right edge on one row; (iv) the phone's VoiceOver reading order and a real-device pass, which stay
   M10's. Anything M0 needs still waits on access to the handoff folder. Gates this tick: 312 `sortlens-ui`
   tests, clippy `-D warnings`, `cargo xtask ci`, `cargo xtask snapshot` and `cargo xtask mobile ios`.
   **2026-11-29 (M2, destructive confirmations):** the handoff folder still answers `ls:
   ~/Documents/sortlens-mac-handoff-20260504-190347-main: Operation not permitted` (macOS TCC EPERM), so M0
   remains blocked and its parity matrix stays unwritten; this tick did not invent one. The delete
   confirmation, Recently Deleted, the empty-bin question and the folder/collection/keyword confirmation now
   paint through the shared `dialog_page` on a narrow screen, each with one body its desktop window also
   paints, so `Move to the Trash`, `Empty bin` and `Cancel` are elements the iOS tree reaches (M2 progress
   above). The next tickets in order: (i) the remaining windows — Export, Apply, the shortcut editor,
   Rename, Tag edit, the cull summary, the receipt, the suggest sheet and the move receipt — each needs the
   same page/body split; (ii) make the open page modal in the tree so the bar and the grid behind it stop
   being reachable; (iii) wrap the language radios, which still run off the page's right edge on one row;
   (iv) the phone's VoiceOver reading order and a real-device pass, which stay M10's. Anything M0 needs still
   waits on access to the handoff folder.
   **2026-11-29 (M2, record dialogs):** the handoff folder still answers `ls:
   ~/Documents/sortlens-mac-handoff-20260504-190347-main: Operation not permitted` (macOS TCC EPERM), so M0
   remains blocked and its parity matrix stays unwritten; this tick did not invent one. Rename, the keyword
   rename, the cull summary, the Batch applied receipt and the Moved receipt now paint through the shared
   `dialog_page` on a narrow screen, each with one body its desktop window also paints, so `Save`, `Rename`,
   `Apply…`, `Keep culling`, `Discard`, `Put them back` and `Done` are elements the iOS tree reaches (M2
   progress above). The next tickets in order: (i) the two remaining windows — the shortcut editor and the suggest
   sheet — need the same page/body split, with the editor's own widget and the sheet's results viewport
   considered rather than copied mechanically; (ii) make the open page modal in the tree so the bar and the grid
   behind it stop being reachable; (iii) wrap the language radios, which still run off the page's right edge on
   one row; (iv) the phone's VoiceOver reading order and a real-device pass, which stay M10's. Anything M0 needs
   still waits on access to the handoff folder. Gates this tick: 313 `sortlens-ui` tests, `cargo clippy -p
   sortlens-ui --all-targets -- -D warnings`, the fmt check, `cargo xtask ci`, `cargo xtask snapshot` (every
   published output unchanged) and `cargo xtask mobile ios`. Not run: `cargo xtask mobile android` (this Mac has
   no Android NDK) and `cargo xtask screenshots` (the known font-gap failure, and no committed baseline shows a
   phone dialog). Xcode 27.2 (27B52) and the booted iPhone 17 simulator (iOS 27.0) are present; the paired
   iPhone 15 is `unavailable` and one Apple Development identity exists, so the pages are verified in the tree
   `accesskit_winit` hands to iOS, not in a device pass.
   **2026-11-29 (M2, the suggest sheet):** the handoff folder still answers `ls:
   ~/Documents/sortlens-mac-handoff-20260504-190347-main: Operation not permitted` (macOS TCC EPERM; Python's
   `os.listdir` reports `[Errno 1] Operation not permitted`), so M0 remains blocked and its parity matrix stays
   unwritten; this tick did not invent one. The suggested-keywords sheet is now a page: its `Suggest for the whole
   library`, `Clear`, `Stop` and header `Close` are elements the iOS tree reaches, and the page's own scroll
   replaces the window's nested 320-point results box (M2 progress above). The next tickets in order: (i) the
   shortcut editor is the last `egui::Window` on the phone; (ii) make the open page modal in the tree so the bar
   and the grid behind it stop being reachable; (iii) wrap the language radios, which still run off the page's
   right edge on one row; (iv) the phone's VoiceOver reading order and a real-device pass, which stay M10's.
   Anything M0 needs still waits on access to the handoff folder. Gates this tick: 314 `sortlens-ui` tests, the full `cargo xtask ci` (fmt, workspace clippy `-D warnings`, workspace tests,
    and the layers/roots/assets/fonts/version/attribution/a11y/docs/templates/workflows checks),
    `cargo xtask snapshot` (every published output unchanged), and `cargo xtask mobile` for both the iOS
    and Android targets (the NDK was found under the local Android SDK). Not run: `cargo xtask screenshots`
    (the known font-gap failure, and no committed baseline paints a phone dialog). Xcode 27.2 and the booted
    iPhone 17 simulator (iOS 27.0) are present; the paired iPhone 15 is `unavailable`, so the page is verified
    in the tree `accesskit_winit` hands to iOS, not in a device pass.
   **2026-11-29 (M2, the shortcut editor page; M0 album/folder grid):** the handoff folder reads, so the
   earlier TCC entries above are historical: M0's source audit now covers the viewer, the swipe review, the
   Info sheet and the album/folder `grid.tsx` route. The shortcut editor was the last `egui::Window` on a
   phone; `shortcut_editor_dialog` now paints `dialog_page` + `ShortcutsDialog::ui` when `state.narrow` (the
   same rebinding, conflicts, named sets and JSON import/export body), with the localized
   `Keyboard shortcuts` heading, a 44-point `Close` that cancels, and the desktop's `show` untouched. The
   red test read a window named `Keyboard shortcuts` and no `Close`; the page test now reaches `Close`,
   `Filter:`, `Search:`, `OK` and `Cancel` from the window root under the leaf rule and clears
   `state.shortcut_editor` after `Close`. The grid audit recorded that `/grid` is server-backed
   (`useBrowse`, the fourteen browse params), its visible filter sheet only offers two sorts, and its
   drag-to-extend and selection overflow are unported; the Library tab's `TimelineGallery` is next, then
   the album hierarchy, search, For You, places, stats and the server client. Gates this tick: the targeted
   page test, `cargo test -p sortlens-ui` (326 passed), `cargo clippy -p sortlens-ui --all-targets -- -D
   warnings`, `cargo fmt --all -- --check`, and the full `cargo xtask ci` (fmt, workspace clippy `-D
   warnings`, workspace tests, and the layers/roots/assets/fonts/version/attribution/a11y/docs/templates/
   workflows checks), and `cargo xtask mobile ios` built the host. Open: the page is not modal in the tree,
   and the language radios still run off the right edge; no real-device VoiceOver pass exists (kept for M10).
   **2026-11-29 (M2, page modality; next the album hierarchy):** the open page is now modal in the tree.
   `show` computes `phone_page_open` from the same flags `dialogs` uses and skips the bar, the docks and
   the canvas while it holds, so the page `dialogs` paints is the only surface in the frame; it also
   consumes Escape and the host's back itself, because the canvas's `keyboard` pass no longer runs, and
   re-measures the shell in the same frame. The red test read `the open page takes IMG_0001.jpg out of the
   tree: [... "IMG_0003.jpg", "IMG_0002.jpg", "IMG_0001.jpg", "More", "Insights", "Cull", "For You", ...]`;
   the test now passes with the page's `Close` and `Match phone appearance` present, the former bar-tab
   and grid-cell coordinates inert, and the shell's names back after `Close`. Gates this tick: 328
   `sortlens-ui` tests, `cargo clippy -p sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all --
   --check`, the full `cargo xtask ci`, `cargo xtask snapshot` and `cargo xtask mobile ios`. Android
   cannot build on this Mac (the NDK's `aarch64-linux-android-clang` is absent), and `cargo xtask
   screenshots` was not run (the known font-gap failure). Next: M0's
   album hierarchy audit (`(tabs)/albums.tsx` and the album detail route), then search, For You, places,
   stats and the server client; a real-device VoiceOver pass stays M10's.
   **2026-11-29 (M0 album hierarchy; M5's Albums page):** the handoff folder reads, so the album
   hierarchy is audited rather than inferred: `(tabs)/albums.tsx` is a server-backed directory (its
   `load()` calls four list endpoints plus the stored auto-upload mode and album), with Folders and
   Collections rows that open the already-audited `/grid` by `folder_ids`/`collection_id`, then People &
   Places, Media Types, Utilities and Keywords sections, an ellipsis menu (create album/collection, upload,
   auto-upload keep/remove) and no album route of its own — the details, and the gaps, are in M0 above.
   The local half of that screen now ships as the phone's `Albums` page (`phone_albums_page`): Folders from
   `engine.root_volumes()` (count, `· away` when unmounted, favourite star) and Collections from
   `engine.collections()` (favourites first), each row selecting the same scope the sidebar selects and
   landing on `View::Library`, reached from `More` and painted by `dialog_page` so it is modal in the tree.
   The red test `the_phones_albums_page_lists_scopes_and_opens_one` could not find `Albums` in `More`; it
   now reads the page's `Folders`/`Collections` and their counts, opens the collection to one grid cell and
   the folder back to three, and closes on Escape. Gates this tick: 329 `sortlens-ui` tests, the full
   `cargo xtask ci` exit 0 (fmt, workspace clippy `-D warnings`, workspace tests, and the layers/roots/
   assets/fonts/version/attribution/a11y/docs/templates/workflows checks), `cargo xtask mobile ios` exit 0,
   and `cargo fmt --all -- --check`. Not run: `cargo xtask mobile android` (this Mac's NDK still lacks
   `aarch64-linux-android-clang`, as the previous tick found) and `cargo xtask screenshots` (the known
   font-gap failure, and no committed baseline paints this page). The page is verified in the
   `accesskit_update` the iOS host consumes, not in a simulator or device pass — the paired iPhone 15 is
   still `unavailable`. Next: the search tab's audit, then For You, places, stats, the album page's
   server-only sections and the server client; a real-device VoiceOver pass stays M10's.
   **2026-11-30 (M1, the device bundle installs):** `cargo xtask ios device` could not finish: the crate
   declares a `cdylib` for Android, and cargo linked that dylib for the iOS target too, where the Keychain
   calls `secret.rs` makes are C symbols only the host's `ios/main.m` defines, so the build stopped on
   `_sortlens_mobile_secret_{get,set,delete}`. The iOS host only links the static library, so `build` now
   runs `cargo rustc ... --crate-type staticlib` through a named `cargo_arguments`, pinned by
   `the_ios_build_emits_only_the_static_library_the_host_links`; the device bundle then built and linked
   cleanly. Signed with the owner's existing local Apple Development identity and the installed development
   profile for `app.sortlens.mobile` (no certificate, profile, team identifier or device identifier is in
   the repository) and installed with `xcrun devicectl device install` on the paired iPhone 15 (iOS 26.7.1)
   that earlier notes called `unavailable`; `devicectl` reports the app installed. The launch was denied
   because the phone was locked (`SBMainWorkspace` `Locked`), so the launch report and a first frame are
   not yet observed: unlock and launch `app.sortlens.mobile`, then read `Library/Application
   Support/Sortlens/launch-report.log`. Gates: `cargo test -p xtask
   the_ios_build_emits_only_the_static_library_the_host_links`, the device `cargo xtask ios device` link
   and `codesign --verify --deep --strict`. Not run: the full `cargo xtask ci` (the edit is the iOS build
   command and its test), `cargo xtask mobile android` (no NDK clang on this Mac) and `cargo xtask
   screenshots`. Next: the viewer slice named in the priority section above; this unblocks the real-device
   pass M10 owns.
2. On each scheduled run, read this plan and current repository state, coordinate with active agents, choose one bounded unchecked slice, implement it with a failing-then-passing test and verify the relevant device/simulator behavior when available. Record evidence and the exact next slice; update this file and `docs/ROADMAP.md` when behavior or status changes. The slice ends with `git add`-ing the files this tick owns, a signed-off-by-style commit on the current branch, and `git push` exit 0 — the lease is re-enabled only after the push succeeds. Other agents' uncommitted files may stay dirty in the working tree; that is allowed and must not be staged.
3. Never discard, overwrite, commit or push another person's changes, credentials, certificates, photo libraries or unrelated files. Do not force a clean tree or ship fake checks. If the handoff remains inaccessible, report it and pursue only independent work; do not fabricate its feature inventory. If a genuine blocker prevents the next slice, describe the required access or decision rather than silently ending the whole roadmap.
4. The very first scheduled tick that lands this contract on `main` must include `docs/MOBILE_PLAN.md` itself in a bootstrap commit so the doc is tracked; subsequent ticks read this file from git at the start of the run. The scheduler's STEP 0 disables the lease and STEP LAST re-enables it only after the push — see `docs/scheduled_prompts/sortlens-continue-loop.md` for the full body.
