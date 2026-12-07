//! Where the phone keeps the library and where it looks for photographs.
//!
//! Pure path logic, so it is tested on the machine that builds the app.

use std::path::{Path, PathBuf};

use crate::prefs::ActiveSource;

/// The catalog directory under the app's private data directory.
#[must_use]
pub fn library_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Library")
}

/// The catalog folder the active library source opens (SL-J11).
///
/// This phone's own library keeps the folder it has always had, so an upgrade opens the catalog it
/// left rather than an empty one beside it. The desktop's catalog is mirrored into a folder of its
/// own: never inside the phone's library, so clearing or rebuilding one cannot take the other, and
/// a folder this phone never scans, watches or imports from because its rows are the server's.
#[must_use]
pub fn active_library_dir(data_dir: &Path, active: ActiveSource) -> PathBuf {
    match active {
        ActiveSource::Phone => library_dir(data_dir),
        ActiveSource::Server => data_dir.join("Server").join("Library"),
    }
}

/// The thumbnail cache, beside the library and safe to delete.
#[must_use]
pub fn cache_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Cache").join("thumbs")
}

/// The computer's thumbnail cache (SL-J11.4): the pictures the desktop sent for its own rows, kept
/// under the mirror's folder rather than beside this phone's library.
///
/// A cache of its own, for the reason the two catalogs are two: clearing the computer's pictures
/// leaves this phone's library warm, and a switch between the two never reads a tier made for the
/// other machine's photographs.
#[must_use]
pub fn mirror_cache_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Server").join("Cache").join("thumbs")
}

/// Where the phone writes the JPEG derivatives it imports from the Photos library. It is a cache:
/// clearing it loses the imported previews, never an original, and the next import rewrites them.
#[must_use]
pub fn photo_import_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Cache").join("photos")
}

/// Where the computer's photographs land when this phone copies them into its own library
/// (SL-J11.7). A durable folder beside the library, not a cache: once copied, these files are the
/// phone's own photographs and the catalog's rows point here.
#[must_use]
#[allow(dead_code)]
pub fn computer_copy_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("From computer")
}

/// Dedicated Downloads folder for explicitly downloaded originals (SL-J12 S7b).
///
/// Kept outside every cache folder (`Cache/thumbs`, `Server/Cache/thumbs`, `Cache/photos`) so
/// automatic thumbnail or preview cache eviction NEVER removes a downloaded original.
#[must_use]
pub fn downloads_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Downloads")
}

/// Downloads folder exposed to the user: `<Documents>/Downloads` on iOS (visible in Files), and
/// `<data_dir>/Downloads` on desktop/test hosts (SL-J12 S7b).
#[must_use]
pub fn documents_downloads_dir(data_dir: &Path) -> PathBuf {
    #[cfg(target_os = "ios")]
    {
        let _ = data_dir;
        documents_dir().join("Downloads")
    }
    #[cfg(not(target_os = "ios"))]
    {
        downloads_dir(data_dir)
    }
}

/// Ephemeral staging directory for files downloaded only to hand to the OS share sheet; deleted
/// on share completion, cancel, or next launch (SL-J12 S7b).
#[must_use]
pub fn share_temp_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Cache").join("share")
}

/// The last component of a path, for a notice.
#[must_use]
pub fn folder_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// The app's data container a path lives in, if it lives in one.
///
/// iOS puts an app's documents under `…/Containers/Data/Application/<identifier>/…`. Nothing a
/// desktop or Android build deals with has that shape, so those paths answer `None` and are never
/// mistaken for a container.
#[must_use]
pub fn app_container(path: &Path) -> Option<PathBuf> {
    let parts: Vec<std::path::Component<'_>> = path.components().collect();
    for index in 0..parts.len().saturating_sub(3) {
        if is_named(parts[index], "Containers")
            && is_named(parts[index + 1], "Data")
            && is_named(parts[index + 2], "Application")
            && matches!(parts[index + 3], std::path::Component::Normal(_))
        {
            let mut container = PathBuf::new();
            for component in &parts[..=index + 3] {
                container.push(component.as_os_str());
            }
            return Some(container);
        }
    }
    None
}

fn is_named(component: std::path::Component<'_>, name: &str) -> bool {
    matches!(component, std::path::Component::Normal(part) if part.to_str() == Some(name))
}

/// The saved roots left under a data container this install no longer owns.
///
/// A reinstall (or `simctl install`) can move the app's whole data container, and the catalog moves
/// with it while its roots stay absolute paths into the old one. Those photos can never be read
/// again, yet `sync_root` only marks files missing and keeps the root, so the old rows would count
/// beside the live copies. Returns the roots to forget: the directory is gone *and* the path names
/// another container. A folder merely absent from the current container is not returned — a restore
/// in progress must not lose a catalog behind the person's back — and neither is a folder outside
/// the sandbox shape.
#[must_use]
pub fn roots_in_previous_containers(roots: &[String], data_dir: &Path) -> Vec<String> {
    let Some(current) = app_container(data_dir) else {
        // A build without a sandbox container has nothing it can prove stale.
        return Vec::new();
    };
    roots
        .iter()
        .filter(|root| {
            let path = Path::new(root);
            !path.exists() && app_container(path).is_some_and(|container| container != current)
        })
        .cloned()
        .collect()
}

/// The folders a phone keeps photographs in, filtered to those that exist and can be listed.
///
/// Android shares the camera roll as files under shared storage once the media permission is
/// granted. iOS keeps the photo library behind its own API, so until that is wired the app reads
/// the folder the Files app shows for it. A desktop build of this crate (used by the tests) reads
/// the user's Pictures folder.
#[must_use]
pub fn photo_roots() -> Vec<PathBuf> {
    candidates().into_iter().filter(|path| std::fs::read_dir(path).is_ok()).collect()
}

/// The folder the Files app shows for this phone. It exists whether or not it is visible: iOS hides
/// an empty file-sharing folder, which is why the guide puts the first item there.
#[cfg(target_os = "ios")]
#[must_use]
pub fn documents_dir() -> PathBuf {
    home().map(|home| home.join("Documents")).unwrap_or_else(|| PathBuf::from("."))
}

/// What a folder looked like at one moment: how many entries it held and its own modification
/// time. A photograph copied in through Files changes at least one of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FolderStamp {
    modified: Option<std::time::SystemTime>,
    entries: usize,
}

/// Read a folder's stamp. A folder that cannot be listed is indistinguishable from a missing one,
/// which is what a resume should see until it can be read again.
#[must_use]
pub fn folder_stamp(path: &Path) -> FolderStamp {
    let Ok(entries) = std::fs::read_dir(path) else {
        return FolderStamp::default();
    };
    FolderStamp {
        modified: std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok(),
        entries: entries.count(),
    }
}

/// The phone's own folders as the last look found them.
///
/// Files writes into the sandbox without telling the app, and a backgrounded app may not run a
/// frame while it is away. A resume compares these stamps instead of asking the engine to rescan
/// every folder, so only a folder that actually changed is scanned again.
#[derive(Clone, Debug, Default)]
pub struct FolderWatch {
    stamps: Vec<(PathBuf, FolderStamp)>,
    store: Option<PathBuf>,
}

/// Where the last look's stamps are kept between launches. A process that was ended in the
/// background has no memory of the folder, so the file is what lets the next launch notice a
/// photograph copied in while it was gone.
#[must_use]
pub fn folder_stamps(data_dir: &Path) -> PathBuf {
    data_dir.join("own-folders.tsv")
}

impl FolderWatch {
    #[must_use]
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            stamps: roots
                .into_iter()
                .map(|root| {
                    let stamp = folder_stamp(&root);
                    (root, stamp)
                })
                .collect(),
            store: None,
        }
    }

    /// Open the watch for a launch, reading the stamps a previous process saved.
    ///
    /// A missing or damaged file is no memory at all: the current look is recorded rather than
    /// reported as a change, so a first launch does not scan a folder it has just written its own
    /// guide into. A file that exactly describes the current folders reports no change.
    #[must_use]
    pub fn open(roots: Vec<PathBuf>, store: PathBuf) -> Self {
        let stored = read_stamps(&store);
        let mut watch = Self {
            stamps: Vec::new(),
            store: Some(store),
        };
        match stored {
            Some(mut stamps) => {
                stamps.retain(|(root, _)| roots.iter().any(|current| current == root));
                watch.stamps = stamps;
            }
            None => {
                watch.stamps = roots
                    .into_iter()
                    .map(|root| {
                        let stamp = folder_stamp(&root);
                        (root, stamp)
                    })
                    .collect();
            }
        }
        watch.save();
        watch
    }

    /// Take a fresh look and answer the roots that changed since the last one. A root that was not
    /// there last time counts as changed: it may hold the photograph that brought it into being.
    pub fn changed(&mut self, roots: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut changed = Vec::new();
        let mut stamps = Vec::with_capacity(roots.len());
        for root in roots {
            let stamp = folder_stamp(&root);
            let previous = self.stamps.iter().find(|(seen, _)| *seen == root).map(|(_, stamp)| *stamp);
            if previous != Some(stamp) {
                changed.push(root.clone());
            }
            stamps.push((root, stamp));
        }
        self.stamps = stamps;
        changed
    }

    /// Record a folder at the moment its scan starts, so the next resume does not offer the same
    /// folder again.
    pub fn remember(&mut self, roots: &[PathBuf]) {
        for root in roots {
            let stamp = folder_stamp(root);
            if let Some((_, seen)) = self.stamps.iter_mut().find(|(path, _)| path == root) {
                *seen = stamp;
            } else {
                self.stamps.push((root.clone(), stamp));
            }
        }
        self.save();
    }

    /// Write the stamps beside the library, atomically: a half-written file is no file at all.
    fn save(&self) {
        let Some(path) = &self.store else {
            return;
        };
        let mut body = String::new();
        for (root, stamp) in &self.stamps {
            let Some(root) = root.to_str() else {
                continue;
            };
            if root.contains('\n') {
                continue;
            }
            let when = match stamp.modified.and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()) {
                Some(elapsed) => format!("{}.{}", elapsed.as_secs(), elapsed.subsec_nanos()),
                None => "-".to_string(),
            };
            body.push_str(&format!("{when}\t{}\t{root}\n", stamp.entries));
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let temporary = path.with_extension("tsv.tmp");
        if std::fs::write(&temporary, body).is_ok() {
            let _ = std::fs::rename(&temporary, path);
        }
    }
}

/// Read the stamps a previous launch saved. A line that does not parse poisons the whole file:
/// treating it as no memory costs one launch of detection, while guessing could scan the wrong
/// folder or never scan the right one.
fn read_stamps(path: &Path) -> Option<Vec<(PathBuf, FolderStamp)>> {
    let body = std::fs::read_to_string(path).ok()?;
    let mut stamps = Vec::new();
    for line in body.lines() {
        let mut parts = line.splitn(3, '\t');
        let when = parts.next()?;
        let entries = parts.next()?.parse::<usize>().ok()?;
        let root = parts.next()?;
        if root.is_empty() {
            return None;
        }
        let modified = if when == "-" {
            None
        } else {
            let (seconds, nanos) = when.split_once('.')?;
            let seconds = seconds.parse::<u64>().ok()?;
            let nanos = nanos.parse::<u32>().ok()?;
            Some(std::time::UNIX_EPOCH + std::time::Duration::new(seconds, nanos))
        };
        stamps.push((PathBuf::from(root), FolderStamp { modified, entries }));
    }
    Some(stamps)
}

/// The note the phone puts in its Documents folder. iOS hides an app's file-sharing folder while it
/// holds nothing (seen on the iOS 27 simulator), so a fresh install would otherwise have no Files
/// entry point. The name says what the folder is for before the note is opened.
pub const FILES_GUIDE: &str = "Put photos here.txt";

/// What the guide says. Plain on purpose: it is written before the app's settings and its
/// localization are loaded.
pub const FILES_GUIDE_TEXT: &str = "Copy photos or videos here from the Files app. Sortlens reads this folder when you return to it.\n";

/// Make sure the phone's Documents folder exists and carries the guide. Returns whether this call
/// created the guide. An existing file is never replaced, even one the person wrote.
///
/// # Errors
///
/// The folder or the guide could not be written.
pub fn ensure_files_guide(documents: &Path) -> std::io::Result<bool> {
    std::fs::create_dir_all(documents)?;
    let path = documents.join(FILES_GUIDE);
    let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error),
    };
    if let Err(error) = std::io::Write::write_all(&mut file, FILES_GUIDE_TEXT.as_bytes()) {
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok(true)
}

#[cfg(target_os = "android")]
fn candidates() -> Vec<PathBuf> {
    ["DCIM", "Pictures"]
        .iter()
        .map(|name| PathBuf::from("/storage/emulated/0").join(name))
        .collect()
}

#[cfg(target_os = "ios")]
fn candidates() -> Vec<PathBuf> {
    home().map(|home| vec![home.join("Documents")]).unwrap_or_default()
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn candidates() -> Vec<PathBuf> {
    home().map(|home| vec![home.join("Pictures")]).unwrap_or_default()
}

#[cfg(not(target_os = "android"))]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The directory the iOS app keeps its library in: the sandbox's Application Support.
#[cfg(target_os = "ios")]
#[must_use]
pub fn ios_data_dir() -> PathBuf {
    home()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library")
        .join("Application Support")
        .join("Sortlens")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_and_its_cache_live_under_the_app_data_directory() {
        let data = Path::new("/data/app");
        assert_eq!(library_dir(data), Path::new("/data/app/Library"));
        assert_eq!(cache_dir(data), Path::new("/data/app/Cache/thumbs"));
        assert!(
            !cache_dir(data).starts_with(library_dir(data)),
            "deleting the cache never touches the library"
        );
        assert_eq!(photo_import_dir(data), Path::new("/data/app/Cache/photos"));
        assert!(
            !photo_import_dir(data).starts_with(library_dir(data)),
            "imported derivatives live in the cache, not inside the catalog"
        );
    }

    /// SL-J11: the phone's own catalog keeps the folder it has always had, so an upgrade opens
    /// the library it left; the server's mirror gets one of its own, beside it and never inside it.
    #[test]
    fn the_servers_library_is_a_folder_of_its_own_and_the_phones_never_moves() {
        let data = Path::new("/data/app");
        assert_eq!(
            active_library_dir(data, ActiveSource::Phone),
            library_dir(data),
            "a phone that upgrades opens the catalog it already had"
        );
        let server = active_library_dir(data, ActiveSource::Server);
        assert_eq!(server, Path::new("/data/app/Server/Library"));
        assert_ne!(server, library_dir(data), "two sources, two catalogs");
        assert!(
            !server.starts_with(library_dir(data)) && !library_dir(data).starts_with(&server),
            "neither catalog lives inside the other: clearing one cannot take the other"
        );
        for source in ActiveSource::ALL {
            assert!(
                !active_library_dir(data, source).starts_with(cache_dir(data)),
                "a catalog is never a cache folder"
            );
        }
    }

    /// The computer's pictures are a cache of their own (SL-J11.4): kept under the mirror's folder
    /// and never inside either catalog, so clearing it loses pictures the desktop can send again
    /// rather than rows a catalog points at.
    #[test]
    fn the_computers_thumbnails_keep_a_cache_of_their_own() {
        let data = Path::new("/data/app");
        assert_eq!(mirror_cache_dir(data), Path::new("/data/app/Server/Cache/thumbs"));
        assert_ne!(mirror_cache_dir(data), cache_dir(data), "two libraries, two caches");
        for library in [library_dir(data), active_library_dir(data, ActiveSource::Server)] {
            assert!(
                !mirror_cache_dir(data).starts_with(&library) && !library.starts_with(mirror_cache_dir(data)),
                "a cache is never inside a catalog, nor a catalog inside the cache"
            );
        }
    }

    #[test]
    fn a_folder_is_named_by_its_last_component() {
        assert_eq!(folder_name("/storage/emulated/0/DCIM/"), "DCIM");
        assert_eq!(folder_name("C:\\Photos\\Trip"), "Trip");
        assert_eq!(folder_name("/"), "/");
    }

    #[test]
    fn only_folders_that_can_be_listed_are_offered() {
        for root in photo_roots() {
            assert!(std::fs::read_dir(root).is_ok());
        }
    }

    /// The Files route: a photograph copied into a folder the phone watches changes it, and the
    /// resume after that copy scans it once. Looking again at an unchanged folder scans nothing.
    #[test]
    fn a_folder_is_scanned_once_after_a_photograph_appears() {
        let unique = format!("sortlens-watch-{}-{}", std::process::id(), line!());
        let root = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&root).expect("a disposable folder");
        let mut watch = FolderWatch::new(vec![root.clone()]);
        assert!(watch.changed(vec![root.clone()]).is_empty(), "an unchanged folder is not a resume");
        std::fs::write(root.join("dropped-in.jpg"), b"fixture").expect("a disposable photo");
        assert_eq!(
            watch.changed(vec![root.clone()]),
            vec![root.clone()],
            "a photograph dropped in is one scan"
        );
        assert!(
            watch.changed(vec![root.clone()]).is_empty(),
            "the same photograph is not a second scan"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The process may be ended while it is away. The next launch reads the stamps the previous one
    /// saved, so a photograph copied in while the app was gone is still one scan.
    #[test]
    fn a_folder_stamp_survives_a_relaunch() {
        let unique = format!("sortlens-stamps-{}-{}", std::process::id(), line!());
        let root = std::env::temp_dir().join(unique).join("Documents");
        std::fs::create_dir_all(&root).expect("a disposable folder");
        std::fs::write(root.join("first.jpg"), b"fixture").expect("a disposable photo");
        let store = root.parent().expect("the temporary root").join("own-folders.tsv");
        let roots = vec![root.clone()];
        let mut first = FolderWatch::open(roots.clone(), store.clone());
        assert!(
            first.changed(roots.clone()).is_empty(),
            "the first launch records what it sees instead of scanning it"
        );
        first.remember(&roots);
        std::fs::write(root.join("second.jpg"), b"fixture").expect("a second disposable photo");
        let mut after_relaunch = FolderWatch::open(roots.clone(), store);
        assert_eq!(
            after_relaunch.changed(roots.clone()),
            roots,
            "a copy made while the process was gone is one scan"
        );
        let _ = std::fs::remove_dir_all(root.parent().expect("the temporary root"));
    }

    /// A fresh install has an empty folder, and iOS 27 hides an empty file-sharing folder from
    /// Files. The guide is what gives the route its door, and a second launch must not replace it.
    #[test]
    fn a_phone_folder_gets_one_guide_and_a_person_keeps_their_own_file() {
        let unique = format!("sortlens-guide-{}-{}", std::process::id(), line!());
        let documents = std::env::temp_dir().join(unique).join("Documents");
        assert!(
            ensure_files_guide(&documents).expect("a disposable folder can hold the guide"),
            "the first launch writes the guide"
        );
        let guide = documents.join(FILES_GUIDE);
        assert_eq!(std::fs::read_to_string(&guide).expect("the guide is readable"), FILES_GUIDE_TEXT);
        assert!(
            !ensure_files_guide(&documents).expect("a second launch needs no write"),
            "one guide, written once"
        );
        std::fs::write(&guide, "the person's own note").expect("a disposable note");
        assert!(
            !ensure_files_guide(&documents).expect("an existing file is not an error"),
            "the guide never replaces a file"
        );
        assert_eq!(
            std::fs::read_to_string(&guide).expect("the note is readable"),
            "the person's own note"
        );
        let _ = std::fs::remove_dir_all(&documents);
    }

    /// A sandbox path names its container; a path with only part of the shape, or no shape at all,
    /// does not. Only the sandbox shape may be dropped automatically.
    #[test]
    fn a_sandbox_path_names_the_container_it_lives_in() {
        assert_eq!(
            app_container(Path::new("/var/mobile/Containers/Data/Application/AB-12/Documents")),
            Some(PathBuf::from("/var/mobile/Containers/Data/Application/AB-12"))
        );
        assert_eq!(
            app_container(Path::new("/var/mobile/Containers/Data/Application/AB-12")),
            Some(PathBuf::from("/var/mobile/Containers/Data/Application/AB-12")),
            "the container itself lives in its container"
        );
        assert_eq!(app_container(Path::new("/Users/example/Pictures")), None);
        assert_eq!(app_container(Path::new("/var/mobile/Containers/Data/Application")), None);
        assert_eq!(app_container(Path::new("/data/app/Library")), None);
    }

    /// The cleanup is narrow on purpose: a missing root under another container is forgotten; a
    /// missing root under this one (a restore in progress) is not, a root that still exists is not,
    /// and a folder outside the sandbox shape is the person's own Remove.
    #[test]
    fn a_root_left_in_a_previous_container_is_forgotten_and_a_missing_root_in_this_one_is_not() {
        let old = "/var/mobile/Containers/Data/Application/OLD/Documents".to_owned();
        let new = "/var/mobile/Containers/Data/Application/NEW/Documents".to_owned();
        let data_dir = Path::new("/var/mobile/Containers/Data/Application/NEW/Library/Application Support/Sortlens");
        let roots = vec![old.clone(), new.clone(), "/Users/example/Pictures".to_owned()];
        assert_eq!(roots_in_previous_containers(&roots, data_dir), vec![old]);

        // A folder outside the sandbox: a desktop build's data directory has no container, so
        // nothing is dropped even when a saved path happens to be missing.
        assert!(roots_in_previous_containers(&roots, Path::new("/Users/example/Library/Sortlens")).is_empty());

        // A root that still exists is a live library, not a leftover, whatever its container.
        let unique = format!("sortlens-places-{}-{}", std::process::id(), line!());
        let present = std::env::temp_dir().join(unique).join("Containers/Data/Application/OLD/Documents");
        std::fs::create_dir_all(&present).expect("a disposable folder");
        let present = present.to_string_lossy().to_string();
        let data_dir = std::env::temp_dir()
            .join(format!("sortlens-places-current-{}", std::process::id()))
            .join("Containers/Data/Application/NEW/Library/Application Support/Sortlens");
        assert!(
            roots_in_previous_containers(std::slice::from_ref(&present), &data_dir).is_empty(),
            "an existing container root is not stale"
        );
        let _ = std::fs::remove_dir_all(Path::new(&present).ancestors().nth(4).expect("the temporary root"));
    }
}
