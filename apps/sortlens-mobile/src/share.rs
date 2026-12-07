// The phone's Share row: the run's photographs handed to the system's own share sheet.
//
// The handoff shares a JPEG preview it downloads beside its cache, because its viewer reads
// remote objects. This build's viewer reads the library on the device, so the file the row
// shares is the photograph the library already holds: no copy is written to fake one, and a
// photograph whose file is gone is counted rather than passed off as shared. The sheet itself
// is the host's; a host without one, which is every build but the iOS app, says so instead of
// pretending a share happened.

// The host's one bridge is an `extern "C"` symbol, as `secret.rs`'s Keychain calls are.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sortlens_core::PhotoId;
use sortlens_engine::Engine;
use sortlens_remote::client::{Abort, Client, DownloadProgress, RenditionChoice, RenditionKind, RenditionSizes, Transport, part_path};
use sortlens_ui::{ShareChoiceRow, ShareRenditionKind, i18n};

static SHARE_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// What a host whose share sheet is absent says, which is every host but the iOS app.
#[must_use]
pub fn unavailable() -> String {
    i18n::tr("Sharing is not available on this phone").to_owned()
}

/// What a run whose photographs have no readable file says: there is nothing to present.
#[must_use]
pub fn nothing() -> String {
    i18n::tr("Nothing to share: the chosen photos have no readable files").to_owned()
}

/// One run resolved against the library: the files a sheet can present, and how many the
/// library still names whose file is not on disk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShareReport {
    /// The files to hand to the sheet, in the run's own order.
    pub paths: Vec<PathBuf>,
    /// Photographs the library still names but whose file could not be found.
    pub missing: usize,
}

impl ShareReport {
    /// How many photographs the run named, shared and missing together.
    #[must_use]
    pub fn total(&self) -> usize {
        self.paths.len() + self.missing
    }
}

/// The library's files for `ids`, in the run's order. A photograph whose path is gone is
/// counted rather than dropped, so the host can say what the sheet did not carry.
#[must_use]
pub fn prepare(engine: &Engine, ids: &[PhotoId]) -> ShareReport {
    let mut report = ShareReport::default();
    for id in ids {
        match engine.path_of(*id) {
            Some(path) if path.is_file() => report.paths.push(path),
            _ => report.missing += 1,
        }
    }
    report
}

/// Hand the run's readable files to `sheet` once, and answer what the run held.
///
/// One sheet for the whole run: a second presentation while the first is up would replace
/// the sheet the person is looking at. A run with nothing to present asks for no sheet at all,
/// and a sheet that refuses is the run's answer rather than a share.
pub fn share(engine: &Engine, ids: &[PhotoId], sheet: &mut dyn FnMut(&[PathBuf]) -> Result<(), String>) -> Result<ShareReport, String> {
    let report = prepare(engine, ids);
    if report.paths.is_empty() {
        return Err(nothing());
    }
    sheet(&report.paths)?;
    Ok(report)
}

/// The system's share sheet for `paths`.
///
/// iOS draws it: the host gathers one URL per file and presents a `UIActivityViewController`
/// over the screen the viewer owns. A refusal is the caller's sentence to show, never a share
/// that quietly did nothing.
#[cfg(target_os = "ios")]
pub fn sheet(paths: &[PathBuf]) -> Result<(), String> {
    use std::ffi::c_char;

    if paths.is_empty() {
        return Err(nothing());
    }
    let mut owned: Vec<Vec<u8>> = Vec::with_capacity(paths.len());
    for path in paths {
        let bytes = path.to_string_lossy();
        // A path with an interior NUL cannot be handed to UIKit as a C string, and no file the
        // library indexed has one: refuse the run rather than presenting fewer files than asked.
        if bytes.as_bytes().contains(&0) {
            return Err(unavailable());
        }
        let mut terminated = bytes.as_bytes().to_vec();
        terminated.push(0);
        owned.push(terminated);
    }
    let mut pointers: Vec<*const c_char> = owned.iter().map(|bytes| bytes.as_ptr().cast::<c_char>()).collect();
    // SAFETY: the host takes a count and reads that many pointers, so the null terminator is
    // belt and braces rather than the length's source. Both vectors outlive the call.
    pointers.push(std::ptr::null());
    unsafe extern "C" {
        fn sortlens_mobile_share_files(paths: *const *const c_char, count: usize) -> isize;
    }
    // SAFETY: `pointers` holds `owned.len()` live NUL-terminated byte strings plus the terminator,
    // and the host reads only `owned.len()` of them.
    let presented = unsafe { sortlens_mobile_share_files(pointers.as_ptr(), owned.len()) };
    if presented == 0 { Ok(()) } else { Err(unavailable()) }
}

/// The system's share sheet for `paths`, absent off iOS.
#[cfg(not(target_os = "ios"))]
pub fn sheet(_paths: &[PathBuf]) -> Result<(), String> {
    Err(unavailable())
}

/// Present a single temporary share file in the system share sheet and delete it on completion or
/// dismissal (SL-J12 S7b).
#[cfg(target_os = "ios")]
pub fn sheet_temp(path: &Path) -> Result<(), String> {
    use std::ffi::c_char;

    let bytes = path.to_string_lossy();
    if bytes.is_empty() || bytes.as_bytes().contains(&0) {
        let _ = std::fs::remove_file(path);
        return Err(unavailable());
    }
    let mut terminated = bytes.as_bytes().to_vec();
    terminated.push(0);
    unsafe extern "C" {
        fn sortlens_mobile_share_temp_file(path: *const c_char) -> isize;
    }
    // SAFETY: `terminated` is a live NUL-terminated UTF-8 path string for the duration of the call.
    let presented = unsafe { sortlens_mobile_share_temp_file(terminated.as_ptr().cast::<c_char>()) };
    if presented == 0 {
        Ok(())
    } else {
        let _ = std::fs::remove_file(path);
        Err(unavailable())
    }
}

/// Off iOS there is no system share sheet; delete the temporary file immediately and report why.
#[cfg(not(target_os = "ios"))]
pub fn sheet_temp(path: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(path);
    Err(unavailable())
}

/// Convert the server's `/rendition/<id>/sizes` payload into UI share-sheet rows (SL-J12 S7b).
#[must_use]
pub fn share_rows_from_sizes(sizes: &RenditionSizes) -> Vec<ShareChoiceRow> {
    sizes
        .choices
        .iter()
        .map(|choice| ShareChoiceRow {
            kind: match choice.kind {
                RenditionKind::Original => ShareRenditionKind::Original,
                RenditionKind::FullJpeg => ShareRenditionKind::FullJpeg,
                RenditionKind::ReducedJpeg => ShareRenditionKind::ReducedJpeg,
            },
            format: choice.format.clone(),
            extension: choice.extension.clone(),
            width: choice.width,
            height: choice.height,
            bytes: choice.bytes,
            edge: choice.edge,
            quality: choice.quality,
        })
        .collect()
}

/// Build a temporary file path under `temp_dir` whose filename preserves the photograph's stem
/// and carries `choice.extension` so receiving apps see the honest format (`.dng`/`.cr3`/`.jpg`).
#[must_use]
pub fn temp_share_path(temp_dir: &Path, photo_id: PhotoId, photo_name: &str, choice: &RenditionChoice) -> PathBuf {
    let safe_leaf = crate::copy::safe_name(photo_name, &format!("photo-{}", photo_id.0));
    let stem = safe_leaf
        .rsplit_once('.')
        .map(|(s, _)| s)
        .filter(|s| !s.is_empty())
        .unwrap_or(&safe_leaf);
    let ext = choice
        .extension
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    let ext = if ext.is_empty() { "bin".to_string() } else { ext };
    let seq = SHARE_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    temp_dir.join(format!("share-{}-{}-{seq}-{stem}.{ext}", std::process::id(), photo_id.0))
}

/// RAII guard guaranteeing a temporary share file (and any `.part` sibling) is always removed.
struct TempShareGuard {
    path: PathBuf,
}

impl Drop for TempShareGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(part_path(&self.path));
    }
}

/// Stream the chosen rendition or original into a temporary file under `temp_dir` for sharing.
///
/// On error or cancellation, both the destination temp file and its `.part` file are deleted
/// immediately so a cancelled share leaves zero files behind (SL-J12 S7b).
pub fn download_remote_share_temp<T, P>(
    client: &mut Client<T>,
    temp_dir: &Path,
    photo_id: PhotoId,
    photo_name: &str,
    choice: &RenditionChoice,
    cancel: &Abort,
    progress: P,
) -> Result<PathBuf, String>
where
    T: Transport,
    P: FnMut(DownloadProgress),
{
    if cancel.is_tripped() {
        return Err("cancelled".to_owned());
    }
    std::fs::create_dir_all(temp_dir).map_err(|error| error.to_string())?;
    let dest = temp_share_path(temp_dir, photo_id, photo_name, choice);
    let cleanup = |p: &Path| {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(part_path(p));
    };
    if let Err(error) = client.download_choice(photo_id, choice, &dest, progress, cancel) {
        cleanup(&dest);
        return Err(error.to_string());
    }
    if cancel.is_tripped() {
        cleanup(&dest);
        return Err("cancelled".to_owned());
    }
    Ok(dest)
}

/// Download `choice` for `photo_id` to a temp file, hand the real temp file path to `present`,
/// and always delete the temp file (and any `.part`) on completion, error, or cancellation
/// (SL-J12 S7b).
#[allow(clippy::too_many_arguments)]
pub fn share_remote_choice<T, P, S>(
    client: &mut Client<T>,
    temp_dir: &Path,
    photo_id: PhotoId,
    photo_name: &str,
    choice: &RenditionChoice,
    cancel: &Abort,
    progress: P,
    mut present: S,
) -> Result<(), String>
where
    T: Transport,
    P: FnMut(DownloadProgress),
    S: FnMut(&[PathBuf]) -> Result<(), String>,
{
    let dest = download_remote_share_temp(client, temp_dir, photo_id, photo_name, choice, cancel, progress)?;
    let _guard = TempShareGuard { path: dest.clone() };
    if cancel.is_tripped() {
        return Err("cancelled".to_owned());
    }
    present(std::slice::from_ref(&dest))
}

/// Sweep any stale temp share files left over from a prior terminated launch.
pub fn cleanup_stale_share_temp(temp_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(temp_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sortlens_engine::{Filter, Sort};
    use sortlens_testkit::Fixture;

    /// A disposable library of three photographs, scanned and ready to share.
    fn library(name: &str) -> (Fixture, Engine) {
        let fixture = Fixture::new(name);
        let root = fixture.root().join("photos");
        std::fs::create_dir_all(&root).expect("root");
        for index in 1..=3 {
            let file = format!("IMG_000{index}.jpg");
            std::fs::copy(fixture.jpeg(&file, [30, 60 * index as u8, 140], 48, 48), root.join(&file)).expect("copy");
        }
        let mut engine = Engine::open(fixture.root().join("library")).expect("library opens");
        engine
            .run("library.addFolder", &serde_json::json!({ "path": root.to_string_lossy() }))
            .expect("scan starts");
        for _ in 0..600 {
            if engine.poll().is_some() {
                continue;
            }
            if engine.scan_progress().is_some() {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            }
            break;
        }
        (fixture, engine)
    }

    fn ids(engine: &Engine) -> Vec<PhotoId> {
        engine
            .page(&Filter::default(), Sort::Natural, 0, 10)
            .photos
            .iter()
            .map(|photo| photo.id)
            .collect()
    }

    /// One sheet carries the run in its own order, and a photograph whose file is gone is counted
    /// rather than silently left out of the answer.
    #[test]
    fn one_sheet_carries_the_runs_readable_files_in_its_order() {
        let (_fixture, engine) = library("phone-share-order");
        let ids = ids(&engine);
        assert_eq!(ids.len(), 3, "the fixture's three photos");
        let run = [ids[2], ids[0], PhotoId(9999)];
        let mut sheets: Vec<Vec<PathBuf>> = Vec::new();
        let report = share(&engine, &run, &mut |paths| {
            sheets.push(paths.to_vec());
            Ok(())
        })
        .expect("the run shares");

        assert_eq!(sheets.len(), 1, "one sheet for the whole run");
        assert_eq!(sheets[0].len(), 2, "the two photographs with files");
        assert_eq!(Some(sheets[0][0].clone()), engine.path_of(ids[2]));
        assert_eq!(Some(sheets[0][1].clone()), engine.path_of(ids[0]));
        assert_eq!(report.paths, sheets[0], "the report is what the sheet was handed");
        assert_eq!(report.missing, 1, "the third photograph's file is gone");
        assert_eq!(report.total(), 3, "the run named three");
    }

    /// Nothing readable asks for no sheet: a presentation with no item would trap on a device.
    #[test]
    fn a_run_with_no_readable_file_asks_for_no_sheet() {
        let (_fixture, engine) = library("phone-share-nothing");
        let mut asked = 0;
        let refused = share(&engine, &[PhotoId(9999)], &mut |_paths| {
            asked += 1;
            Ok(())
        });
        assert_eq!(refused, Err(nothing()));
        assert_eq!(asked, 0, "no sheet is presented for an empty run");
    }

    /// A sheet that refuses is the run's answer, not a share: the caller shows the sentence.
    #[test]
    fn a_refusal_from_the_sheet_is_the_runs_answer() {
        let (_fixture, engine) = library("phone-share-refusal");
        let run = ids(&engine);
        let refused = share(&engine, &run[..1], &mut |_paths| Err("The sheet refused".to_owned()));
        assert_eq!(refused, Err("The sheet refused".to_owned()));
    }

    /// A host without a sheet says so rather than reporting a share that never happened.
    #[cfg(not(target_os = "ios"))]
    #[test]
    fn the_share_sheet_is_absent_on_a_host_without_one() {
        assert_eq!(sheet(&[PathBuf::from("/tmp/IMG_0001.jpg")]), Err(unavailable()));
    }

    /// Fetching `/rendition/<id>/sizes` populates the phone share sheet with Original, Full JPEG,
    /// and Reduced JPEG, each showing format, dimensions, exact byte size, and its plain-language
    /// quality cost note (SL-J12 S7b).
    #[test]
    fn the_share_sheet_offers_three_renditions_with_their_sizes() {
        use sortlens_remote::client::{Client, ClientError, RenditionKind, Response, Transport};
        use sortlens_ui::{ShareRenditionKind, ShareSheetPhase, ShareSheetState, UiState, shell};

        struct FakeSizesTransport;
        impl Transport for FakeSizesTransport {
            fn request(&mut self, method: &str, path: &str, _headers: &[(String, String)], _body: &[u8]) -> Result<Response, ClientError> {
                assert_eq!((method, path), ("GET", "/rendition/7/sizes"));
                let body = serde_json::json!({
                    "ok": true,
                    "id": 7,
                    "name": "IMG_0007.dng",
                    "choices": [
                        {
                            "kind": "original",
                            "format": "DNG",
                            "extension": "dng",
                            "mime": "image/x-adobe-dng",
                            "width": 6000,
                            "height": 4000,
                            "bytes": 48_234_112_u64,
                            "edge": null,
                            "quality": null
                        },
                        {
                            "kind": "full_jpeg",
                            "format": "JPEG",
                            "extension": "jpg",
                            "mime": "image/jpeg",
                            "width": 4096,
                            "height": 2731,
                            "bytes": 3_842_100_u64,
                            "edge": 4096,
                            "quality": 92
                        },
                        {
                            "kind": "reduced_jpeg",
                            "format": "JPEG",
                            "extension": "jpg",
                            "mime": "image/jpeg",
                            "width": 2048,
                            "height": 1365,
                            "bytes": 842_190_u64,
                            "edge": 2048,
                            "quality": 80
                        }
                    ]
                });
                Ok(Response {
                    status: 200,
                    body: body.to_string().into_bytes(),
                })
            }
        }

        let mut client = Client::paired("tok-share", FakeSizesTransport);
        let sizes = client.rendition_sizes(PhotoId(7)).expect("sizes answer");
        assert_eq!(sizes.choices.len(), 3);
        assert_eq!(sizes.choices[0].kind, RenditionKind::Original);
        assert_eq!(sizes.choices[1].kind, RenditionKind::FullJpeg);
        assert_eq!(sizes.choices[2].kind, RenditionKind::ReducedJpeg);

        let (_fixture, mut engine) = library("phone-share-sheet-ui");
        let mut thumbs = sortlens_ui::Thumbnails::new(_fixture.root().join("cache"));
        let mut state = UiState::new(sortlens_ui::ThemeKind::default(), 0.0);
        state.narrow = true;
        state.library_asked = true;
        state.share_sheet = Some(ShareSheetState::from_choices(
            sizes.id,
            sizes.name.clone(),
            share_rows_from_sizes(&sizes),
        ));

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(390.0, 844.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            let _ = shell::show(ui, &mut state, &mut engine, &mut thumbs);
        });
        output.textures_delta.clear();
        let update = output.platform_output.accesskit_update.expect("accesskit tree");
        let labels: Vec<String> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label().map(str::to_owned))
            .collect();
        let joined = labels.join(" | ");
        assert!(joined.contains("Original"), "Original row missing: {joined}");
        assert!(joined.contains("Full JPEG"), "Full JPEG row missing: {joined}");
        assert!(joined.contains("Reduced JPEG"), "Reduced JPEG row missing: {joined}");
        assert!(joined.contains("lossless"), "Original cost note missing: {joined}");
        assert!(
            joined.contains("slight loss, opens anywhere"),
            "Full JPEG cost note missing: {joined}"
        );
        assert!(
            joined.contains("smaller, visible on zoom"),
            "Reduced JPEG cost note missing: {joined}"
        );
        assert!(
            joined.contains("6000") && joined.contains("4000"),
            "Original dims missing: {joined}"
        );
        assert!(
            joined.contains("4096") && joined.contains("2731"),
            "Full JPEG dims missing: {joined}"
        );
        assert!(
            joined.contains("2048") && joined.contains("1365"),
            "Reduced JPEG dims missing: {joined}"
        );
        assert!(
            matches!(
                state.share_sheet.as_ref().map(|s| &s.phase),
                Some(ShareSheetPhase::Choosing(rows))
                    if rows.len() == 3
                    && rows[0].kind == ShareRenditionKind::Original
                    && rows[0].bytes == 48_234_112
                    && rows[1].bytes == 3_842_100
                    && rows[2].bytes == 842_190
            ),
            "sheet holds all three exact byte counts"
        );
    }

    /// Sharing Original delivers a temp file with the raw extension and raw magic bytes; sharing
    /// Full/Reduced JPEG delivers a `.jpg` temp file with JPEG magic bytes (`FF D8 FF`), and both
    /// temp files are deleted after the sheet returns (SL-J12 S7b).
    #[test]
    fn sharing_the_original_presents_the_raw_and_sharing_the_jpeg_presents_a_jpeg() {
        use sortlens_remote::client::{
            Abort, Client, ClientError, RenditionChoice, RenditionKind, Response, StreamConsumer, StreamHead, Transport,
        };

        struct FakeMediaTransport {
            raw_bytes: Vec<u8>,
            jpeg_bytes: Vec<u8>,
        }

        impl Transport for FakeMediaTransport {
            fn request(
                &mut self,
                _method: &str,
                _path: &str,
                _headers: &[(String, String)],
                _body: &[u8],
            ) -> Result<Response, ClientError> {
                unreachable!("share_remote_choice must stream via request_stream")
            }

            fn request_stream(
                &mut self,
                method: &str,
                path: &str,
                _headers: &[(String, String)],
                _body: &[u8],
                consumer: &mut dyn StreamConsumer,
            ) -> Result<StreamHead, ClientError> {
                assert_eq!(method, "GET");
                let (bytes, mime) = if path == "/original/42" {
                    (&self.raw_bytes, "image/x-adobe-dng")
                } else if path == "/rendition/42/4096?format=jpeg&q=92" {
                    (&self.jpeg_bytes, "image/jpeg")
                } else {
                    panic!("unexpected path: {path}");
                };
                let head = StreamHead {
                    status: 200,
                    content_length: Some(bytes.len() as u64),
                    content_range: None,
                    content_type: Some(mime.to_string()),
                    headers: vec![("content-type".to_string(), mime.to_string())],
                };
                consumer.on_head(&head)?;
                consumer.on_chunk(bytes)?;
                Ok(head)
            }
        }

        let fixture = Fixture::new("share-raw-vs-jpeg");
        let temp_dir = fixture.root().join("share-temp");
        // Little-endian TIFF/DNG magic bytes (`II*\0`) + payload.
        let mut raw_bytes = vec![0x49, 0x49, 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00];
        raw_bytes.extend_from_slice(&[0xAB; 256]);
        let jpeg_path = fixture.jpeg("seed.jpg", [120, 80, 40], 64, 48);
        let jpeg_bytes = std::fs::read(&jpeg_path).expect("real jpeg");
        assert!(jpeg_bytes.starts_with(&[0xFF, 0xD8, 0xFF]));

        let mut client = Client::paired(
            "tok-share",
            FakeMediaTransport {
                raw_bytes: raw_bytes.clone(),
                jpeg_bytes: jpeg_bytes.clone(),
            },
        );
        let cancel = Abort::new();

        let original_choice = RenditionChoice {
            kind: RenditionKind::Original,
            format: "DNG".to_string(),
            extension: "dng".to_string(),
            mime: "image/x-adobe-dng".to_string(),
            width: 6000,
            height: 4000,
            bytes: raw_bytes.len() as u64,
            edge: None,
            quality: None,
        };
        let mut seen_raw_path = None;
        let mut seen_raw_magic = Vec::new();
        share_remote_choice(
            &mut client,
            &temp_dir,
            PhotoId(42),
            "IMG_0042.dng",
            &original_choice,
            &cancel,
            |_| {},
            |paths| {
                assert_eq!(paths.len(), 1);
                let p = &paths[0];
                seen_raw_path = Some(p.clone());
                seen_raw_magic = std::fs::read(p).expect("temp raw readable while sheet open");
                Ok(())
            },
        )
        .expect("sharing original succeeds");
        let raw_handed = seen_raw_path.expect("sheet received raw path");
        assert_eq!(raw_handed.extension().and_then(|e| e.to_str()), Some("dng"));
        assert!(seen_raw_magic.starts_with(&[0x49, 0x49, 0x2A, 0x00]), "raw TIFF/DNG magic");
        assert_eq!(seen_raw_magic, raw_bytes);
        assert!(!raw_handed.exists(), "temp raw file deleted after sheet completes");

        let jpeg_choice = RenditionChoice {
            kind: RenditionKind::FullJpeg,
            format: "JPEG".to_string(),
            extension: "jpg".to_string(),
            mime: "image/jpeg".to_string(),
            width: 64,
            height: 48,
            bytes: jpeg_bytes.len() as u64,
            edge: Some(4096),
            quality: Some(92),
        };
        let mut seen_jpg_path = None;
        let mut seen_jpg_magic = Vec::new();
        share_remote_choice(
            &mut client,
            &temp_dir,
            PhotoId(42),
            "IMG_0042.dng",
            &jpeg_choice,
            &cancel,
            |_| {},
            |paths| {
                assert_eq!(paths.len(), 1);
                let p = &paths[0];
                seen_jpg_path = Some(p.clone());
                seen_jpg_magic = std::fs::read(p).expect("temp jpeg readable while sheet open");
                Ok(())
            },
        )
        .expect("sharing jpeg succeeds");
        let jpg_handed = seen_jpg_path.expect("sheet received jpeg path");
        assert_eq!(jpg_handed.extension().and_then(|e| e.to_str()), Some("jpg"));
        assert!(seen_jpg_magic.starts_with(&[0xFF, 0xD8, 0xFF]), "JPEG SOI magic");
        assert_eq!(seen_jpg_magic, jpeg_bytes);
        assert!(!jpg_handed.exists(), "temp jpeg file deleted after sheet completes");
    }

    /// Cancelling an in-flight share download aborts the stream, never opens the OS share sheet,
    /// and leaves zero temp or `.part` files on disk (SL-J12 S7b).
    #[test]
    fn a_cancelled_share_leaves_no_temp_file() {
        use sortlens_remote::client::{
            Abort, Client, ClientError, RenditionChoice, RenditionKind, Response, StreamConsumer, StreamHead, Transport,
        };

        struct SlowChunkTransport {
            chunks: Vec<Vec<u8>>,
        }

        impl Transport for SlowChunkTransport {
            fn request(
                &mut self,
                _method: &str,
                _path: &str,
                _headers: &[(String, String)],
                _body: &[u8],
            ) -> Result<Response, ClientError> {
                unreachable!()
            }

            fn request_stream(
                &mut self,
                _method: &str,
                _path: &str,
                _headers: &[(String, String)],
                _body: &[u8],
                consumer: &mut dyn StreamConsumer,
            ) -> Result<StreamHead, ClientError> {
                let total: u64 = self.chunks.iter().map(|c| c.len() as u64).sum();
                let head = StreamHead {
                    status: 200,
                    content_length: Some(total),
                    content_range: None,
                    content_type: Some("image/jpeg".to_string()),
                    headers: Vec::new(),
                };
                consumer.on_head(&head)?;
                for chunk in &self.chunks {
                    consumer.on_chunk(chunk)?;
                }
                Ok(head)
            }
        }

        let fixture = Fixture::new("share-cancel-cleanup");
        let temp_dir = fixture.root().join("share-temp");
        let mut client = Client::paired(
            "tok-cancel",
            SlowChunkTransport {
                chunks: vec![vec![0xFF; 32 * 1024], vec![0xD8; 32 * 1024], vec![0x00; 32 * 1024]],
            },
        );
        let cancel = Abort::new();
        let cancel_on_first_chunk = cancel.clone();
        let choice = RenditionChoice {
            kind: RenditionKind::ReducedJpeg,
            format: "JPEG".to_string(),
            extension: "jpg".to_string(),
            mime: "image/jpeg".to_string(),
            width: 2048,
            height: 1365,
            bytes: 96 * 1024,
            edge: Some(2048),
            quality: Some(80),
        };
        let mut presented = false;
        let outcome = share_remote_choice(
            &mut client,
            &temp_dir,
            PhotoId(9),
            "IMG_0009.dng",
            &choice,
            &cancel,
            move |_progress| {
                // Cancel mid-download as soon as the first chunk hits disk.
                cancel_on_first_chunk.trip();
            },
            |_paths| {
                presented = true;
                Ok(())
            },
        );

        assert!(outcome.is_err(), "cancelled share returns Err");
        assert!(!presented, "OS share sheet must never open after cancellation");
        let leftovers: Vec<PathBuf> = std::fs::read_dir(&temp_dir)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        assert!(leftovers.is_empty(), "no temp or .part file may remain after cancel: {leftovers:?}");
    }
}
