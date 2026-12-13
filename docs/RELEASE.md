# Releasing Sortlens

One version, declared once. `[workspace.package] version` in the root `Cargo.toml` is the only place a
number is written; every member inherits it with `version.workspace = true`, and
`sortlens_core::VERSION` is `env!("CARGO_PKG_VERSION")`, so the About window, `sortlens-cli --version`
and the release tag cannot disagree. `cargo xtask version` fails when a crate declares its own version or
stops inheriting the workspace one, and it runs as part of `cargo xtask ci`.

## What a release contains

| Artefact | Built from | Notes |
| --- | --- | --- |
| `sortlens` | `apps/sortlens` | the window |
| `sortlens-cli` | `apps/sortlens-cli` | everything the window does, plus `mcp` and `diagnostics` |
| `docs/` | the repository | the plan, the behaviour contract, the pack format |

There is no installer yet. The binaries are what a release attaches, with a SHA-256 next to each one, so
someone can check the file they downloaded is the file that was built. Signed and notarised macOS builds,
a Windows MSI and a Linux AppImage are M10 work that needs signing identities this repository does not
have — see the roadmap rather than assuming they exist.

## Cutting one

1. `cargo xtask ci` must be green on `main`, and so must the `snapshot` and `deny` jobs. A release from a
   red tree is a release nobody can bisect.
2. Bump the version in the root `Cargo.toml` only, then `cargo xtask version` to prove nothing else
   carries a number.
3. Update `CHANGELOG`-style prose in `CHECKPOINT.md` if the release covers more than one commit, and check
   `docs/ROADMAP.md` — its unchecked rows and the section above are what the release notes repeat, because
   a user deciding whether to install this needs the absences as much as the features.
   Re-read **"What this version does not have"** against the tree in the same pass: every bullet names a
   roadmap row, so a row ticked since the last release is a bullet that now understates what shipped
   (the localisation bullet outlived SL-L07 by two weeks). The counts it can be checked against are
   `crates/ui/src/i18n.rs`'s `LANGUAGES` and `wc -l crates/ui/src/i18n/*.tsv`.
4. `git tag vX.Y.Z && git push --tags`. The release workflow runs the same checks, builds the two
   binaries on macOS, Linux and Windows, and attaches them with checksums.
5. Read the generated release page before announcing it: a workflow that attached a stale binary would
   look identical to one that attached the right one.

## What this version does not have

Named here because a release is where "later" turns into "not in it". These are **tracked work, not
decisions**: each line points at the roadmap phase that closes it (`docs/ROADMAP.md`, "Completion
phases"), and the list shrinks as those rows are ticked.

- **Models are pinned, downloaded on consent, and the models can now be asked questions.** Tagging
  suggestions come from the photo's own EXIF, from keyword packs you write or install, from what the
  pinned YOLOS-tiny detector sees in a 384 px preview of each photo, and — when the pinned CLIP
  ViT-B/32 pair is installed — from which pack keywords the photo resembles by meaning: each pack's
  keywords are embedded once (CLIP BPE tokenisation, the shipped upstream vocabulary) and cached in
  the model store, a 224 px preview is embedded per photo, and every cosine above 0.25 is proposed
  through the same merger as every other source. All of it runs on the CPU by pure-Rust `tract-onnx`
  inference with no network. The model store, the manifest and the refusal to run without a digest are
  built and tested, real permissively licensed weights are pinned by digest (a YOLOS-tiny detector and
  a CLIP ViT-B/32 image + text pair, attributed in `docs/ATTRIBUTION.md`), and Settings → AI can
  install them: the consent-gated `model.install` downloader streams, resumes an interrupted download
  and refuses anything whose size or SHA-256 disagrees with the pin (an explicit, user-initiated
  network call — `crates/ai` itself stays offline). **Every keyword says where it came from**: typed by hand
  (`Manual`), proposed by a model or a pack and accepted (`AI`), read from the file's own sidecar (`XMP`), or
  `Not recorded` for a library written before sources were kept, which is deliberately not guessed at. The
  source is printed on the keyword chip, rides in the same undo step as the word, and is a filter in the window
  and in the CLI (`list --source ai`).
- **Export is Original, JPEG and PNG.** TIFF and WebP export are not planned.
- **The map is schematic until you supply tiles.** Places ships the public-domain Natural Earth 1:110m land
  polygons and coastline, so there is geography with no setup, and it opens fitted to your photographs. A single
  photograph is its own thumbnail pin; clumps are count discs, and the style menu has Auto, Original, Ink, Paper,
  Blueprint and Mono. A real basemap is a `tiles/` folder or a `tiles.mbtiles` archive you supply, and names are a
  `places.txt` you supply; nothing is downloaded.
- **The remote half exists and the phone can use it; the release packs the iOS bundle unsigned.** A
  token-authenticated server (`apps/sortlens-server`), a pairing code, scoped device tokens and resumable
  uploads ship, and Settings → Sync & devices spawns and follows that server. `apps/sortlens-mobile` is the
  native Rust app over the same engine and shell — it indexes the device's photographs, keeps its own settings
  in `config.toml` beside the library, and `cargo xtask mobile` checks both targets. Its Settings → Send to
  desktop pairs with the code the desktop prints — and can test the address first, `GET /health`, no code
  spent — and sends the chosen photographs over the resumable upload
  with keep-or-remove; Remove carries the ack's decision out through the library's audited delete path to the
  phone's trash, and a file the catalog no longer matches is refused, not deleted. The layout is a phone's:
  one dock sheet at a time, a wordless bar, a two-row filter strip and a tray that stays on the screen.
  A release run (`git push --tags`, or a manual run of the `release` workflow for artefacts without a
  release) builds and attaches `sortlens-<version>-android.apk`: `cargo apk build --release` from the
  crate's own `package.metadata.android`, which aligns the APK and signs it with a keystore generated for
  the run and handed to `cargo apk` as `CARGO_APK_RELEASE_KEYSTORE` and its `_PASSWORD` (a release build
  stops before it signs without them), and the workflow then proves the signature with `apksigner verify`
  before attaching the file — a sideloaded APK needs no signing identity, but a key that lets one release
  update another in place is a release secret the owner can add. The build jobs attach their archives as
  workflow artefacts with one glob per line, because `upload-artifact` reads `path` as newline-separated:
  two globs on one line match nothing and still report success. The same workflow's `ios` job, on a
 macOS runner, attaches `sortlens-<version>-ios-unsigned.ipa`:
  the bundle packed into a stored zip under `Payload/Sortlens.app`, with no Apple identity, certificate,
  account or device used. The name says `unsigned` because that package is not installable: signing it
 with the identity the M10 table names is the owner's step. No AAB (that is Play-distribution tooling),
 and no device verification yet — `cargo xtask mobile`
  checks both targets on CI's runners, and running them on hardware waits for a machine with the NDK,
  Xcode and the iOS Photos framework. See §10 of `docs/ARCHITECTURE.md`.
- **The phone's library source is still the phone's own.** SL-J11 (newly planned here, 2026-12-04)
  makes the same shell run on either this phone's library or the owner's computer, chosen in
  onboarding and switchable in Settings, with `Both` meaning both configured and one active at a
  time. Today the phone reads only its own catalog and the paired desktop is one screen beside it;
  the whole-shell mirror, the source chip and the remote write path are SL-J11's phases 2–6, not
  shipped. Phase queue: `docs/ROADMAP.md`'s SL-J11.x rows; design record and limits:
  `docs/MOBILE_PLAN.md`'s "Library sources (SL-J11)" section. Nothing here weakens the transport
  rules above: the Server source is the same paired, pinned-TLS, scoped-token link.
- **The interface speaks six languages besides English.** Settings → Language switches the window and the
  phone between English, العربية, 日本語, 한국어, ไทย, Tiếng Việt and 繁體中文 instantly, and right-to-left
  layout follows the choice; a row a catalogue has not translated falls back to English rather than to a
  blank. The five non-Latin faces the shipped languages need are vendored, so a clone with no
  `craft-fonts` checkout paints them instead of boxes. What is not translated is the product's own name
  and the words the engine reports verbatim. Shortcuts are rebindable: Settings → Shortcuts opens the
  `craft-keymap` editor (rebinding, conflict detection, named sets, craft-keymap JSON import and export),
  and the help and the palette paint the current chords.
- **No installer, no signed builds, no automatic update.** See M10 in the roadmap. What exists is
  the opt-in check: Settings → Updates or `sortlens-cli update-check` asks the project's GitHub
  releases once, with the consent switch off until you turn it on, and nothing is downloaded or
  installed automatically — an update means fetching the source and building, as today.
- **A phone-sized layout.** The Adobe/ArtCraft-style icon-first chrome in `docs/UX.md` shipped for the
  desktop (Phase 3), and a window under 600 points is now laid out as a phone: the docks become one
  full-width sheet at a time, the bar drops its words and keeps five glyphs, and the search field keeps
  the room they leave. The canvas inside that frame is the phone's too — the far-edge rail stands down while
  the inspector is closed and tab-switches beside its open sheet, the filter strip wraps into two rows
  without a second count, and the bottom bar's tray keeps every control on screen. The font set a phone build embeds is trimmed the same
way: `cargo xtask mobile` passes `CRAFT_FONTS_SCRIPTS` (the interface's two scripts plus every shipped
language's), so a phone binary embeds only the faces it could paint. What 3b still lacks is
  the device build and the iOS Photos library.

What *is* in it that older notes denied: HEIC thumbnails (`craft-heif`), PNG, TIFF, WebP, BMP and GIF
thumbnails, RAW previews, the shipped coastline and the tile-folder map.

## Checksums

Every artefact is published with its SHA-256 in a `SHA256SUMS` file next to it, in the format
`sha256sum -c` reads:

```sh
shasum -a 256 sortlens-cli-0.1.0-aarch64-apple-darwin.tar.gz
```

The hash is computed from the file that is uploaded, not from a build artefact that was renamed on the
way, because a checksum of something else is worse than no checksum.

## The icon

The mark is the engraving in `crates/icon`: `rgba()` is rendered by `apps/sortlens/build.rs` into the window icon, and
`svg()` and `png()` are the committed `assets/icon.svg` and `assets/icon.png`. A test holds the files to that picture (`SORTLENS_UPDATE_ICON=1`
rewrites them when the mark changes on purpose). The packaging files are generated from the same pixels:
`assets/icon.ico` carries PNG entries at 16–256 px for Windows and `assets/icon.icns` carries the 32–512 px
PNG slots macOS reads, both checked byte-for-byte by the `sortlens-icon` tests and regenerable with
`cargo xtask icons --update`. What still does not exist is the installer and bundle work that would consume
them, with signing — those remain in `docs/ROADMAP.md`'s M10 absence table, each with its unblocker.
