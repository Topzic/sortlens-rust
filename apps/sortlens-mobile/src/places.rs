//! Where the phone keeps the library and where it looks for photographs.
//!
//! Pure path logic, so it is tested on the machine that builds the app.

use std::path::{Path, PathBuf};

/// The catalog directory under the app's private data directory.
#[must_use]
pub fn library_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Library")
}

/// The thumbnail cache, beside the library and safe to delete.
#[must_use]
pub fn cache_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Cache").join("thumbs")
}

/// Where the phone writes the JPEG derivatives it imports from the Photos library. It is a cache:
/// clearing it loses the imported previews, never an original, and the next import rewrites them.
#[must_use]
pub fn photo_import_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Cache").join("photos")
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
