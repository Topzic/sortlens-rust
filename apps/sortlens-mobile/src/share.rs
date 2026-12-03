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

use std::path::PathBuf;

use sortlens_core::PhotoId;
use sortlens_engine::Engine;
use sortlens_ui::i18n;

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
}
