//! Sortlens for phones and tablets (SL-J10).
//!
//! One engine, one shell, one catalog format: this crate is the desktop application's host with the
//! desktop removed — no title bar, no file dialogs, no reveal-in-folder, no sync server. What the
//! phone adds is where it looks for photographs ([`places`]), where it keeps the choices the shell
//! offers ([`prefs`]), its link to a paired desktop ([`send`]), and the two entry points a phone
//! host calls ([`entry`]). Everything that decides, ranks, culls or paints is `sortlens-engine`
//! and `sortlens-ui`, the same code the desktop runs.

#![deny(unsafe_code)]

pub mod activation;
pub mod appearance;
pub mod back;
pub mod backup;
pub mod copy;
pub mod entry;
pub mod keyboard;
pub mod launch;
pub mod mirror;
pub mod network;
pub mod page_cache;
pub mod pairlink;
pub mod pending;
pub mod photos;
pub mod photos_cache;
pub mod photos_page;
pub mod places;
pub mod prefs;
pub mod sealed;
pub mod secret;
pub mod send;
pub mod share;
pub mod sources;

use std::path::{Path, PathBuf};

use craft_settings::store::SettingsStore;
use egui::{Rect, SafeAreaInsets, pos2};
use sortlens_engine::Engine;
use sortlens_remote::client::SnapshotAnswer;
use sortlens_ui::{Action, LibraryChoice, RemoteSaved, Thumbnails, UiState, apply as apply_theme, i18n};

use crate::prefs::{ActiveSource, LibrarySource, PhonePrefs};
use crate::send::DesktopLink;
use crate::sources::SourceManager;

/// The rectangle the shell may paint in: the window less the phone's safe-area insets, clipped to
/// the window. A desktop reports no insets, so its layout is exactly the whole window.
///
/// The insets come from UIKit through egui-winit (the window's safeAreaInsets, which the host's
/// scene bridge is what makes non-zero). A frame taken mid-rotation can name more than the window
/// holds; the content then goes empty instead of inside out, because a backwards rectangle would
/// paint away from the screen.
fn content_rect(screen: Rect, insets: SafeAreaInsets) -> Rect {
    let min = pos2(
        (screen.min.x + insets.0.left.max(0.0)).min(screen.max.x),
        (screen.min.y + insets.0.top.max(0.0)).min(screen.max.y),
    );
    let max = pos2(
        (screen.max.x - insets.0.right.max(0.0)).max(min.x),
        (screen.max.y - insets.0.bottom.max(0.0)).max(min.y),
    );
    Rect::from_min_max(min, max)
}

/// The safe area with the on-screen keyboard folded into its bottom edge (SL-J10, M1/M2).
///
/// The keyboard is drawn over the window, so the shell must stop above it; iOS reports it as a
/// height of its own rather than as a safe-area inset. The larger of the home indicator and the
/// keyboard wins because the keyboard already covers the home-indicator strip: a 336-point keyboard
/// on a phone with a 34-point bottom inset needs 336 points, not 370. A stale or malformed height
/// is the keyboard down, so a wedged notification cannot leave a permanent band above the keys.
fn layout_insets(insets: SafeAreaInsets, keyboard: f32) -> SafeAreaInsets {
    let keyboard = if keyboard.is_finite() { keyboard.max(0.0) } else { 0.0 };
    let mut margin = insets.0;
    margin.bottom = margin.bottom.max(keyboard);
    SafeAreaInsets(margin)
}

/// The strips the safe area takes from the top and bottom of the window, painted in the shell's
/// chrome colour so the bars continue under the status bar and home indicator instead of ending.
fn safe_bands(screen: Rect, insets: SafeAreaInsets) -> [Rect; 2] {
    let top = (screen.min.y + insets.0.top.max(0.0)).min(screen.max.y);
    let bottom = (screen.max.y - insets.0.bottom.max(0.0)).max(screen.min.y);
    [
        Rect::from_min_max(screen.min, pos2(screen.max.x, top)),
        Rect::from_min_max(pos2(screen.min.x, bottom), screen.max),
    ]
}

/// What a finished page should say about itself. The counts are derivatives the page wrote, not
/// assets it attempted: an iCloud-only original or a decode that failed is not an imported photo.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PageNotice {
    /// The first page wrote derivatives counted against the page's own total; a video is one of
    /// them, because its poster frame is one of the photos the page wrote.
    First { wrote: u32, total: u32 },
    /// A later page wrote photos.
    More { wrote: u32 },
    /// The page attempted photos and none could be read.
    Unreadable,
    /// A later page had no asset after its cursor.
    End,
}

/// The sentence a finished page earns, decided from what the page wrote rather than what it
/// attempted. A page of 120 attempts must not report 120 imports when two derivatives were never
/// written, and a later page whose assets were all unreadable is not the end of the library.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn page_notice(written: u32, total: u32, first_page: bool) -> PageNotice {
    if written > 0 {
        if first_page {
            PageNotice::First { wrote: written, total }
        } else {
            PageNotice::More { wrote: written }
        }
    } else if total == 0 && !first_page {
        PageNotice::End
    } else {
        PageNotice::Unreadable
    }
}

/// Forget catalog roots left under a data container this install no longer owns, and report how
/// many photos left the catalog.
///
/// A reinstall can move the phone app's whole data container while its catalog moves with it, so
/// the catalog's roots are absolute paths into a container that no longer exists. The engine cannot
/// tell a vanished directory from an empty one — a scan of it marks every file missing and keeps
/// the root — so the host drops those roots before it scans anything. Only roots
/// [`places::roots_in_previous_containers`] proves stale are dropped; the person's originals were
/// never touched, and the files under the live container are indexed by the scan that follows.
fn forget_previous_containers(engine: &mut Engine, data_dir: &Path) -> usize {
    let mut forgotten = 0;
    for root in places::roots_in_previous_containers(engine.roots(), data_dir) {
        if let Ok(count) = engine.remove_root(&root) {
            forgotten += count;
        }
    }
    forgotten
}

/// How many of the computer's cells one frame may hand into the paired wire's priority pipeline
/// (SL-J11.4, SL-J12 S3).
///
/// The pipeline itself keeps [`send::THUMB_IN_FLIGHT`] transfers active and bounds its priority
/// queue, so draining a full screen plus its prefetch window in one frame lets visible cells rank
/// ahead of prefetch immediately rather than trickling over several frames.
const MIRROR_WANTS_PER_FRAME: usize = 64;

/// Derive the grid's scroll direction from the cells painted on the previous frame vs this frame.
///
/// Comparing the index of any cell painted on both frames works regardless of sort order (newest
/// first, rating, name, or arbitrary photo ids): if shared cells moved up in painted order
/// (`new_idx < old_idx`), the user scrolled down (`Forward`); if they moved down, `Backward`.
fn detect_scroll_direction(
    previous: &[sortlens_core::PhotoId],
    current: &[sortlens_core::PhotoId],
    fallback: send::ScrollDirection,
) -> send::ScrollDirection {
    for (new_idx, id) in current.iter().enumerate() {
        if let Some(old_idx) = previous.iter().position(|prev| prev == id) {
            if new_idx < old_idx {
                return send::ScrollDirection::Forward;
            }
            if new_idx > old_idx {
                return send::ScrollDirection::Backward;
            }
        }
    }
    fallback
}

/// How many of the computer's pictures the phone keeps between trims of its folder.
///
/// A trim walks the folder, so it is done every so often rather than on every answer. The folder is
/// bounded by the mirror's own budget, and trimming every sixteen pictures keeps it within about a
/// picture's worth of that.
const MIRROR_TRIM_EVERY: u32 = 16;

/// The Backup page's way back: the recorded rollback folder's own name, or `None` when no verified
/// restore has adopted one or the folder it named was deleted in Files.
fn rollback_name(data_dir: &Path) -> Option<String> {
    backup::rollback(data_dir).map(|path| places::folder_name(&path.to_string_lossy()))
}

/// The sentence that refuses a phone-only action while the computer's library is open (SL-J11.3),
/// or `None` when the action belongs to whichever library is reading.
///
/// The computer's library is its owner's, and this phone holds a copy of it. Scanning a folder or
/// adding this phone's photographs would write rows the next sync must refuse to replace, and
/// unpacking a backup over the copy would replace the copy itself; a backup is made where the
/// library lives. The shell hides these doors too — this is the host's own floor, for a keymap or
/// a page the shell does not paint.
fn phone_only_refusal(active: ActiveSource, action: &Action) -> Option<&'static str> {
    if active != ActiveSource::Server {
        return None;
    }
    match action {
        Action::PickFolder | Action::Rescan(_) | Action::RemoveRoot(_) => {
            Some("Add photos on the computer; they arrive here on the next sync.")
        }
        Action::Backup | Action::BackupNow | Action::RestoreBackup | Action::RestoreBackupNow | Action::ReopenRollbackLibrary => {
            Some("Its backups are made on the computer.")
        }
        _ => None,
    }
}

/// How long until a phone reading the computer's library asks it again (SL-J11.8), as the host
/// hands it to the shell's source chip and Settings.
///
/// Only a shell that reads the computer on a paired link has an ask to schedule: a local library,
/// a forgotten pairing or a link with no token is waiting on nothing, whatever the reconnect
/// clock last said. The clock itself is `None` while an ask is in flight and after one lands, so
/// the words appear exactly while the next ask is scheduled.
fn library_retry(wait: Option<std::time::Duration>, reads_server: bool, paired: bool, token: bool) -> Option<std::time::Duration> {
    if reads_server && paired && token { wait } else { None }
}

/// The application: one catalog, one shell, one settings file.
pub struct App {
    /// The one catalog the shell reads. The library-source choice swaps it (SL-J11).
    sources: SourceManager,
    ui: UiState,
    /// The choices the shell offers, kept on the device: the file is what a restart opens from.
    store: SettingsStore<PhonePrefs>,
    /// This phone's own pictures, decoded from the library's files as every build has read them.
    thumbs: Thumbnails,
    /// The computer's pictures (SL-J11.4). Its rows are the mirrored catalog and its files are not
    /// here, so this cache is fed by the paired wire rather than by a decoder, and its folder is the
    /// mirror's own — a switch between the two libraries never reads a tier made for the other.
    mirror_thumbs: Thumbnails,
    /// The cells the computer's grid painted and the ask each one joined, on the thumbnail route.
    /// The size the cell asked for is the size the answer is filed under.
    mirror_grid: std::collections::HashMap<sortlens_core::PhotoId, (u64, u32)>,
    /// The grid cells painted on screen on the previous frame, in painted order, so scrolling
    /// cancels off-screen transfers and ranks prefetch in the direction of travel (SL-J12 S3).
    mirror_visible: Vec<sortlens_core::PhotoId>,
    /// The direction the computer's grid was last seen scrolling.
    mirror_scroll: send::ScrollDirection,
    /// The viewer's active and prefetched tier reads (`Preview` 1024 / `Full` 2048), mapping
    /// `(id, tier)` to the mirror cache `(key, size)` they file under (SL-J12 S6).
    mirror_focus: std::collections::HashMap<(sortlens_core::PhotoId, send::ViewerTier), (u64, u32)>,
    /// The photograph open in the phone viewer on the previous frame, so open/swipe/close
    /// transitions trigger viewer prefetch promotion and cancellation immediately (SL-J12 S6).
    mirror_viewer_active: Option<sortlens_core::PhotoId>,
    /// How many of the computer's pictures the folder has kept since it was last trimmed.
    mirror_kept: u32,
    /// The link to a paired desktop, built from the settings document the file reopens.
    link: DesktopLink,
    /// When to ask the paired computer for its catalogue again (SL-J11.8): a refused read
    /// schedules another, at a growing wait, so a launch that found the computer away is not
    /// stuck until the person switches sources.
    mirror_retry: mirror::Reconnect,
    /// When a mirror that landed is read again (SL-J11.4): a phone left open on the computer's
    /// library shows the photographs the computer added since, without a switch or a relaunch.
    mirror_refresh: mirror::Refresh,
    /// The sequence the copy on this phone was taken at (SL-J11.4), so a refresh asks the
    /// computer only for what it does not already hold. Cleared whenever the pairing changes:
    /// another computer's sequence names an edition this phone has never seen.
    mirror_seq: Option<u64>,
    /// The app's private directory, so the Photos import writes beside its catalog.
    data_dir: PathBuf,
    /// Whether the host is exporting the phone's photo library right now.
    importing: bool,
    /// Whether a tap raised the system prompt and the answer has not been read yet. Only iOS
    /// raises that prompt; the field is kept on every build so the app struct stays one shape.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    awaiting_access: bool,
    /// Folders waiting for the engine's one scan slot, in the order they were found.
    deferred_roots: std::vec::IntoIter<PathBuf>,
    /// Where the next page starts: the capture time and local identifier of the last asset a page
    /// attempted, or `None` for the library's newest photos. A key rather than an offset, so a
    /// library edited between two pages cannot move a photo across the seam.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    import_cursor: Option<photos::Cursor>,
    /// The Photos library's change count as this host has answered it. PhotoKit keeps a running
    /// count; comparing it with the last one read is what turns "the library changed" into a single
    /// offer of a reload instead of a notice on every frame.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    photo_changes: photos::Changes,
    /// Whether the page in flight is a reload: the newest page, read because the library changed.
    /// Only a reload reconciles the cache with the library, because only a reload is the person's
    /// answer to "your library changed" — and only its fetch covers the whole library.
    reloading: bool,
    /// The import's own sentence, held until the page's scan has said its count. The scan finishes
    /// the page's work, so its `Indexed …` notice would otherwise replace the words that say what
    /// the import did, including a cancelled page and the videos the page now shows as posters.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    held_import_notice: Option<String>,
    /// The host's foreground activations as this process has answered them. Returning from Files is
    /// a frame, and this is what tells that frame from any other.
    activation: activation::Generation,
    /// The app's own folders as the last look found them. A photo dropped in through Files changes
    /// the folder's stamp, and the resume after that copy scans only that folder.
    own_folders: places::FolderWatch,
    /// The phone's light/dark appearance as the last frame painted it. Only a launch that follows
    /// the phone reads it; a preset the person chose is never re-themed by the OS.
    appearance: appearance::Watch,
    /// The system backs the host has recorded since the last frame. iOS's left-edge pan has no
    /// navigation stack to pop here, so the viewer answers it like Back; the flag reaches the shell.
    back: back::Watch,
    /// The server's `/rendition/<id>/sizes` payload for the currently open remote share sheet.
    share_choices: Option<sortlens_remote::client::RenditionSizes>,
}

/// The folders a reload rescans: the app's own folders whose contents moved since their last
/// scan, in the order the host found them. They are readable on every phone, with or without
/// Photos access, so a pull on a files-only phone re-reads them the way returning to the app
/// does. A folder that still looks the way its last scan left it is not offered again, so one
/// pull is one scan of each folder that changed.
/// so one pull is one scan of each folder that changed.
fn rescan_roots(watch: &mut places::FolderWatch, roots: Vec<PathBuf>) -> Vec<PathBuf> {
    watch.changed(roots)
}

impl App {
    /// Open the library and the settings under `data_dir` and style the context. The shell's own
    /// title inset is zero: a phone has no traffic lights to clear.
    #[must_use]
    pub fn new(cc: &eframe::CreationContext<'_>, data_dir: PathBuf) -> Self {
        // Whether this is the first launch, read before the settings are opened: the first frame of
        // a phone asks where its photos are (SL-J11.3), and the document that records an answer is
        // written by this same launch. The absence is the one fact that says nobody has answered.
        let first_run = prefs::first_run(&data_dir);
        // The settings first, so the very first frame is already the theme the person chose and the
        // grid opens in the order they left it. A file that could not be read in full is reported
        // before anything else, because its defaults are what is on screen.
        let (mut store, report) = prefs::open(&data_dir);
        // The phone's own light/dark answer, read once here so the first frame is already the right
        // preset; a change while the app runs is read by `poll_appearance`.
        let style = appearance::style();
        let kind = store.get().theme(style);
        sortlens_ui::fonts::install(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx, kind);
        let mut ui = UiState::new(kind, 0.0);
        // Settings offers "Match phone appearance" only where the host can answer; a desktop or
        // Android build leaves the row out rather than promising a setting it cannot read.
        ui.system_appearance = appearance::available();
        store.get().apply(&mut ui);
        // The interface language is a setting, not a session default (SL-L07): restore the saved
        // code before the first frame so every label and text direction match on launch.
        if let Some(lang) = i18n::from_code(&store.get().appearance.language) {
            i18n::set_current(lang);
            i18n::apply_direction(&cc.egui_ctx);
        }
        // A launch with no settings document has not answered the source question yet; every other
        // launch, and every host except the phone, opens with the question already answered.
        ui.library_asked = !first_run;
        // The library-source choice (SL-J11) is written down once, from the pairing the file
        // records, before the catalog the settings name is opened and before any surface can
        // change it: a file from before the choice existed has an answer by the first frame.
        let _ = prefs::migrate_sources(&mut store);
        // The Backup page's way back: the folder the last verified restore replaced, named while it
        // is still on disk. A record naming a folder deleted in Files is no folder to reopen.
        ui.phone_rollback = rollback_name(&data_dir);
        // The computer's copy dates itself (SL-J11.4): the source chip and Settings word the age of
        // the copy this launch opened from the mirror file's own date, before the wire is asked
        // anything — so a phone that has not reached the computer still says how old its copy is.
        ui.library_synced = mirror::synced_at(&data_dir);
        // Sweep any temp share files left over from a prior terminated launch and read the exact
        // byte size of explicitly downloaded originals for Settings (SL-J12 S7b).
        share::cleanup_stale_share_temp(&places::share_temp_dir(&data_dir));
        let downloads_folder = places::documents_downloads_dir(&data_dir);
        ui.downloaded_bytes = copy::downloaded_bytes(&downloads_folder);
        ui.downloaded_count = copy::downloaded_count(&downloads_folder);
        // The trait handler runs outside a frame, so the context it should wake is kept where the
        // host's call can find it. The edge-back recognizer needs the same kind of door.

        // These host callbacks run outside a frame, so the context they should wake is kept where
        // the host's call can find it: the trait handler, the keyboard observer and the edge-back
        // recognizer all need the same kind of door.
        appearance::remember(&cc.egui_ctx);
        keyboard::remember(&cc.egui_ctx);
        back::remember(&cc.egui_ctx);
        // A pairing link (SL-J11.8) arrives before the first frame on a cold start, so the door is
        // installed with the others and the first pass that runs reads it.
        pairlink::remember(&cc.egui_ctx);
        if let Some(text) = prefs::notice(&report) {
            ui.notice(text);
        }
        // Resume where the last page stopped. The saved count is a hint the next page proves, so
        // the row is offered only while Photos may still be read and that count says a page
        // follows; a cursor past the end, or a permission revoked in Settings, starts the next tap
        // at the newest photo instead of at a page that no longer exists.
        let resumed = photos_page::read(&data_dir).filter(|cursor| photos_page::offers_more(Some(cursor), photos::access().can_read()));
        if resumed.is_some() {
            ui.photo_more = true;
        }
        // The catalog the choice names, opened before anything paints: this phone's library unless
        // the settings (and a recorded pairing) name the desktop, with a failure kept as the
        // sentence Settings can show rather than a launch that refuses to start.
        let (mut sources, failure) = SourceManager::open(&data_dir, store.get().active_source());
        if let Some(error) = failure {
            ui.notice(i18n::fmt("The library could not be opened: {error}", &[("error", &error)]));
        }
        // A previous install's container can leave roots behind that can never be read again; they
        // are dropped before anything scans, so the live library is not counted twice.
        forget_previous_containers(sources.engine_mut(), &data_dir);
        // The bearer token is a credential: an older build left it in the settings file, so it
        // moves into the platform's vault before the link opens, and the file never holds it again.
        let vault = secret::open(&data_dir);
        secret::adopt(&mut store, &*vault);
        secret::adopt_pin(&mut store, &*vault);
        let token = vault.get(secret::TOKEN_KEY).unwrap_or_default();
        let pin = sortlens_remote::tls::Pin::parse(&vault.get(secret::PIN_KEY).unwrap_or_default()).ok();
        let desktop = store.get().desktop.clone();
        // The installation id is not a credential, but it is what lets a re-pair revoke this
        // phone's previous server token; a file from an older build mints it once, here.
        let install = prefs::ensure_install(&mut store);
        let own_folders = places::FolderWatch::open(places::photo_roots(), places::folder_stamps(&data_dir));
        let mut app = Self {
            sources,
            ui,
            store,
            thumbs: Thumbnails::new(places::cache_dir(&data_dir)),
            mirror_thumbs: Thumbnails::remote(places::mirror_cache_dir(&data_dir), send::FULL_EDGE),
            mirror_grid: std::collections::HashMap::new(),
            mirror_visible: Vec::new(),
            mirror_scroll: send::ScrollDirection::Forward,
            mirror_focus: std::collections::HashMap::new(),
            mirror_viewer_active: None,
            mirror_kept: 0,
            link: DesktopLink::open(&desktop.host, desktop.port, &token, &desktop.device)
                .with_pin(pin)
                .with_install(install)
                // The last page the desktop listed survives the OS ending the process, so a
                // phone that opens in a tunnel paints what it last saw instead of nothing.
                .with_page_cache(page_cache::path(&data_dir)),
            mirror_retry: mirror::Reconnect::new(),
            mirror_refresh: mirror::Refresh::new(),
            mirror_seq: None,
            data_dir,
            importing: false,
            awaiting_access: false,
            deferred_roots: Vec::new().into_iter(),
            import_cursor: resumed.map(|cursor| photos::Cursor {
                time: cursor.time,
                id: cursor.id,
            }),
            photo_changes: photos::Changes::new(),
            reloading: false,
            held_import_notice: None,
            // Zero, not the count already reached: a process that iOS started fresh still has to hear
            // its own launch, so a folder that changed while it was not running is compared once.
            activation: activation::Generation::new(0),
            own_folders,
            appearance: appearance::Watch::new(style),
            back: back::Watch::new(),
            share_choices: None,
        };
        // What the computer's last copy says it holds badges this phone's cells before the wire
        // is asked anything (SL-J11.6), so a launch with the computer away still shows it.
        app.remember_mirror_held();
        // Pre-register any 8×8 RGB hints carried by the computer's mirror so grid cells paint
        // colour immediately on launch before remote thumbnails arrive (SL-J12 S5).
        app.register_mirror_hints();
        // The computer’s copy can fill while this phone’s library is the one on screen (SL-J11.4).
        // The read is a worker of the link’s own, so a launch never waits on the wire.
        app.sync_mirror();
        app
    }

    /// Start one background read of the paired computer’s catalogue when this setup can read it
    /// (SL-J11.4). The answer lands in poll_link and becomes the mirror the Server source opens;
    /// a setup that reads only this phone, or has no pairing, asks for nothing. The link refuses a
    /// second read while one is in flight, so a launch and a switch cannot ask twice.
    fn sync_mirror(&mut self) {
        if !self.store.get().library_source().reads_server() {
            return;
        }
        self.link.read_snapshot(self.mirror_seq);
    }

    /// Badge this phone's own cells from the computer's last copy (SL-J11.6).
    ///
    /// The wire's answer to "which of these do you have?" lives only in the run that asked, so a
    /// relaunch behind a sleeping computer would otherwise badge nothing. The mirror is the
    /// computer's own catalog, so the keys this phone shares with it are the same answer read from
    /// disk. It answers only for this phone's open library and only while a pairing exists: the
    /// computer's own catalog is never badged as being on the computer, and a forgotten desktop
    /// does not keep a badge from a copy nothing pairs with.
    fn remember_mirror_held(&mut self) {
        if self.sources.active() != ActiveSource::Phone || !self.store.get().desktop.paired() {
            return;
        }
        let keys: Vec<u64> = self.sources.engine().all_photos().iter().map(|photo| photo.key).collect();
        let held = mirror::held_by_mirror(&self.data_dir, &keys);
        if !held.is_empty() {
            self.ui.remember_on_server(held);
        }
    }

    /// Pre-register 8×8 RGB hints carried by the computer's mirror so grid cells paint colour
    /// immediately on launch or source switch before any remote thumbnail lands (SL-J12 S5).
    fn register_mirror_hints(&mut self) {
        if self.sources.active() == ActiveSource::Server {
            self.mirror_thumbs.register_hints(self.sources.engine().all_photos().iter());
        }
    }

    /// Begin indexing the device's photographs. iOS asks PhotoKit for the library on this tap and
    /// exports a bounded recent set; every platform then queues the app's own folders one at a time,
    /// because the engine runs one scan at a time and a second begin_scan is refused.
    fn add_device_photos(&mut self) {
        #[cfg(target_os = "ios")]
        {
            use photos::Access;
            match photos::access() {
                Access::NotDetermined => {
                    // The system prompt is the feedback; the next frames read its answer and
                    // continue the import without a second tap.
                    self.awaiting_access = true;
                    photos::request();
                    return;
                }
                Access::Denied | Access::Restricted => {
                    self.ui.photo_more = false;
                    self.ui.photo_changed = false;
                    self.ui
                        .notice(i18n::tr("Photo access is off. Turn on Photos in Settings to use your library."));
                    return;
                }
                Access::Limited => {
                    self.ui
                        .notice(i18n::tr("Photo access is limited to the photos you chose; change it in Settings."));
                }
                Access::Authorized | Access::Unavailable => {}
            }
            if photos::access().can_read() {
                // This tap is the library's newest page; only `Load more photos` continues from
                // where the last page stopped.
                if !self.importing {
                    self.import_cursor = None;
                    // This tap is the newest page, so the saved cursor names a page that is no
                    // longer where paging stopped: a relaunch mid-import must not resume at it.
                    let _ = photos_page::clear(&self.data_dir);
                }
                self.import_photo_library();
                if self.importing {
                    return;
                }
            }
        }
        let roots = places::photo_roots();
        if roots.is_empty() {
            self.ui.notice(i18n::tr("No photo folders on this device are readable yet"));
            return;
        }
        self.scan_roots(roots);
    }

    /// Start the bounded export of the most recent library photos. The derivatives go to the
    /// cache folder; the end of the run is collected by `poll_import`.
    #[cfg(target_os = "ios")]
    fn import_photo_library(&mut self) {
        if self.importing {
            return;
        }
        let directory = places::photo_import_dir(&self.data_dir);
        // Keep the cache inside its budget *before* the page is written: the pass then never
        // races the export thread over the newest derivatives, and one page is the most the cache
        // can exceed the budget by. A scan in progress is not interrupted on purpose — a
        // derivative it has not read yet must not vanish under it — so the pass waits for the
        // next tap in that window. A cache that cannot be tidied must not refuse the page.
        if self.sources.engine().scan_progress().is_none() {
            let _ = photos_cache::evict(&directory, photos_cache::BUDGET_BYTES);
        }
        if photos::export_page(&directory, self.import_cursor.as_ref(), photos::IMPORT_LIMIT) {
            // A new page is newer than a sentence still waiting for its scan to finish.
            self.held_import_notice = None;
            self.importing = true;
            // The shell swaps the `More` menu's next-page row for `Cancel import` while this is
            // true, so the person can stop a page of a large library that is taking a while.
            self.ui.photo_importing = true;
            if self.import_cursor.is_none() {
                self.ui.notice(i18n::tr("Reading your most recent photos…"));
            } else {
                self.ui.notice(i18n::tr("Reading more photos from your library…"));
            }
        }
    }

    /// The phone's `More` row: read the next page, or say why this build cannot. The host owns the
    /// import, so the shell's row never touches the cache.
    #[cfg(target_os = "ios")]
    fn load_more_photos(&mut self) {
        self.import_photo_library();
    }

    /// A phone without PhotoKit (Android) has no library page to offer; the row is only ever shown
    /// where the iOS host set the flag, so this is the named answer rather than a silent no-op.
    #[cfg(not(target_os = "ios"))]
    fn load_more_photos(&mut self) {
        self.ui.notice(i18n::tr("That is not available on the phone yet"));
    }

    /// Read the system prompt's answer after a tap. A grant continues the import in the same
    /// frame it is seen; a denial says what to change instead of pretending nothing happened.
    #[cfg(target_os = "ios")]
    fn poll_access(&mut self, ctx: &egui::Context) {
        if !self.awaiting_access {
            return;
        }
        match photos::access() {
            photos::Access::NotDetermined => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
            photos::Access::Authorized => {
                self.awaiting_access = false;
                self.import_photo_library();
            }
            photos::Access::Limited => {
                self.awaiting_access = false;
                self.ui
                    .notice(i18n::tr("Photo access is limited to the photos you chose; change it in Settings."));
                self.import_photo_library();
            }
            photos::Access::Denied | photos::Access::Restricted => {
                self.awaiting_access = false;
                self.ui.photo_more = false;
                self.ui.photo_changed = false;
                self.ui
                    .notice(i18n::tr("Photo access is off. Turn on Photos in Settings to use your library."));
            }
            photos::Access::Unavailable => self.awaiting_access = false,
        }
    }

    /// Follow the phone's own light/dark setting, but only for a launch that asked to.
    ///
    /// The host wakes this frame from the window's trait handler; reading the style here rather than
    /// in the handler keeps the change on the same path as the launch, and a preset the person chose
    /// explicitly is left alone. The phone's own answer is read on every frame because the call is
    /// one property read; nothing repaints for it unless the host asked.
    fn poll_appearance(&mut self, ctx: &egui::Context) {
        let Some(style) = self.appearance.poll() else { return };
        if !self.ui.theme_follows_system {
            return;
        }
        let kind = appearance::resolve(&self.store.get().appearance.theme, style);
        if kind != self.ui.theme {
            self.ui.apply_theme(ctx, kind);
            ctx.request_repaint();
        }
    }

    /// Carry a system back the host saw outside a frame into the shell's next pass.
    ///
    /// The recognizer only records the request; reading it here keeps every shell change on the
    /// frame path, so the viewer's layers close in the same order as a tap on Back.
    fn poll_back(&mut self, ctx: &egui::Context) {
        if self.back.poll() {
            self.ui.system_back = true;
            ctx.request_repaint();
        }
    }

    /// Take a pairing link the system opened and put it in the form (SL-J11.8).
    ///
    /// The grammar is `sortlens_remote::link`'s; this only decides what the person sees. A link
    /// that names another computer fills the address, the certificate and the code and opens the
    /// connect page, where Test and Pair are still the person's taps. A phone already paired keeps
    /// its computer: re-pointing it would need the old token forgotten, which is a button in
    /// Settings, not something a link may do. A link the grammar refuses says why, since the line
    /// came from outside this app.
    fn poll_pairing_link(&mut self, ctx: &egui::Context) {
        let Some(pending) = pairlink::take() else { return };
        match pending {
            // The door checked the grammar before it remembered this, so the link parses; a link
            // that somehow does not is still a sentence rather than a panic.
            pairlink::Pending::Link(url) => match sortlens_remote::link::PairingLink::from_uri(&url) {
                Ok(link) => match pairlink::fill(&mut self.ui, &link) {
                    Some(notice) => self.ui.notice(i18n::tr(notice)),
                    None => self.ui.notice(i18n::tr(
                        "This phone is paired already; forget the desktop in Settings to pair with another.",
                    )),
                },
                Err(reason) => self
                    .ui
                    .notice(i18n::fmt("That pairing link could not be used: {reason}", &[("reason", &reason)])),
            },
            // Android starts this app for any `sortlens:` link a person taps, so a refusal is
            // ordinary; it leaves every field alone and says what happened.
            pairlink::Pending::Refused => self.ui.notice(i18n::tr(pairlink::NOT_A_PAIRING_LINK)),
        }
        ctx.request_repaint();
    }

    /// Queue folders for the engine, which accepts one scan at a time.
    ///
    /// A phone folder belongs to this phone's own catalog. While the shell is reading the
    /// computer's mirror, scanning it here would write a phone path into the mirror's ops log,
    /// which then blocks the next snapshot with "changes that have not gone to the computer".
    /// The phone's own catalog is scanned when the person switches back to it.
    fn scan_roots(&mut self, roots: Vec<PathBuf>) {
        if self.sources.active() == ActiveSource::Server {
            return;
        }
        self.deferred_roots = roots.into_iter();
        self.start_next_scan();
    }

    /// Start the next queued folder when the engine's one scan slot is free.
    fn start_next_scan(&mut self) {
        if self.deferred_roots.len() == 0 || self.sources.engine().scan_progress().is_some() {
            return;
        }
        for root in self.deferred_roots.by_ref() {
            let text = root.to_string_lossy().to_string();
            match self.sources.engine_mut().begin_scan(text.clone()) {
                Ok(()) => {
                    self.own_folders.remember(std::slice::from_ref(&root));
                    let folder = places::folder_name(&text);
                    self.ui.notice(i18n::fmt("Indexing {folder}…", &[("folder", &folder)]));
                    return;
                }
                // A folder that vanished between listing it and scanning it is one notice; the
                // next queued folder still gets its turn.
                Err(error) => self.ui.notice(error.to_string()),
            }
        }
    }

    /// Returning to the front is the only moment a folder edited in another app can be noticed:
    /// Files writes into the sandbox without a notification, and a backgrounded app may not run a
    /// frame while it is away. The host counts activations; compare the count, and rescan only the
    /// folders whose contents moved since the last look.
    fn poll_activation(&mut self, ctx: &egui::Context) {
        // An import owns the frame and ends by scanning its own folders, and a scan already in
        // flight owns the engine's one slot. Wait for both, rather than replacing a queue this
        // resume did not create.
        if self.importing || self.sources.engine().scan_progress().is_some() || self.deferred_roots.len() > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
            return;
        }
        if !self.activation.accept(activation::current()) {
            return;
        }
        let changed = self.own_folders.changed(places::photo_roots());
        if changed.is_empty() {
            return;
        }
        self.scan_roots(changed);
        ctx.request_repaint();
    }

    /// Collect the end of the Photos export once. The derivatives land in the cache folder, then
    /// the engine scans it and the app's own folders in order.
    fn poll_import(&mut self, ctx: &egui::Context) {
        if !self.importing {
            return;
        }
        match photos::export_state() {
            photos::Export::Running => {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
            photos::Export::Cancelled => {
                // A cancelled page is not a page: the cursor stays where it was and nothing is
                // saved, so the next tap re-reads the photographs this run did not reach. What it
                // did write is a real derivative, so the cache folder is scanned like any page.
                self.importing = false;
                self.ui.photo_importing = false;
                self.reloading = false;
                let written = photos::written();
                let n = i18n::count(u64::from(written));
                self.held_import_notice = Some(i18n::fmt(
                    "Import cancelled: {n} photo(s) were read from your library",
                    &[("n", &n)],
                ));
                if written > 0 {
                    self.scan_roots(vec![places::photo_import_dir(&self.data_dir)]);
                }
                ctx.request_repaint();
            }
            photos::Export::Finished => {
                self.importing = false;
                self.ui.photo_importing = false;
                let total = photos::export_progress().1;
                let written = photos::written();
                let was_first_page = self.import_cursor.is_none();
                let reloading = std::mem::take(&mut self.reloading);
                // The bridge names the photo this page stopped after — attempted, whether or not it
                // was readable — and the library's own answer decides whether one follows it. The
                // key, not an offset, is what makes a library edited between two pages safe.
                self.import_cursor = photos::export_cursor();
                self.ui.photo_more = photos::has_more();
                let mut sentence = match page_notice(written, total, was_first_page) {
                    PageNotice::First { wrote, total } => {
                        let n = i18n::count(u64::from(wrote));
                        let all = i18n::count(u64::from(total));
                        i18n::fmt("Imported {n} of {total} photo(s) from your library", &[("n", &n), ("total", &all)])
                    }
                    PageNotice::More { wrote } => {
                        let n = i18n::count(u64::from(wrote));
                        i18n::fmt("Imported {n} more photo(s) from your library", &[("n", &n)])
                    }
                    PageNotice::Unreadable => i18n::tr("No photos were readable from your library").to_string(),
                    PageNotice::End => i18n::tr("No more photos in your library").to_string(),
                };
                // A reload is the person's answer to a library that changed, so it is also where
                // the previews of photos that no longer exist go. The pass runs before the scan
                // below, so what the engine indexes is what the cache now holds.
                if reloading && let Some(clause) = Self::prune_clause(self.reconcile_previews()) {
                    sentence.push_str(&clause);
                }
                // The scan that follows would replace this sentence within the frame, so it is held
                // until the page's work is done — the same rule a cancelled page already kept.
                self.held_import_notice = Some(sentence);
                let mut roots = Vec::new();
                if written > 0 {
                    roots.push(places::photo_import_dir(&self.data_dir));
                }
                if !self.ui.photo_more {
                    // The end of the library ends this session's paging; a later tap starts at the
                    // newest photos again rather than after a photo the library no longer holds.
                    self.import_cursor = None;
                    let _ = photos_page::clear(&self.data_dir);
                } else if let Some(cursor) = &self.import_cursor {
                    // Remember the page for the next launch; the saved key is what re-offers it. A
                    // cursor that cannot be written only costs the resume, so it must not fail the
                    // page that just read a person's photos.
                    let saved = photos_page::Cursor {
                        time: cursor.time,
                        id: cursor.id.clone(),
                        more: self.ui.photo_more,
                    };
                    let _ = photos_page::write(&self.data_dir, &saved);
                }
                roots.extend(places::photo_roots());
                self.scan_roots(roots);
                ctx.request_repaint();
            }
            photos::Export::Idle => {
                self.importing = false;
                self.ui.photo_importing = false;
                self.reloading = false;
            }
        }
    }

    /// The sentence a change earns, if any: one per unanswered change, because PhotoKit can report a
    /// single import as several changes and the pending row already offers the newest page, which
    /// covers them all.
    #[cfg(any(target_os = "ios", test))]
    fn library_change_notice(already_offered: bool) -> Option<&'static str> {
        if already_offered {
            None
        } else {
            Some(i18n::tr("Your photo library changed while Sortlens was open."))
        }
    }

    /// The library changed under the open app: say so once, and give the person the `More` menu's
    /// `Reload library` row instead of rewinding paging behind their back. A change that lands
    /// while a page is being read is left for the frame after the page finishes, because the page
    /// fetched the library before the change and its own cursor must stand. A revoked permission
    /// withdraws the offer: there is nothing left to reload.
    ///
    /// egui runs a frame on input or on a request, and a change can arrive while the phone is in
    /// front (an iCloud import, another app's edit). One wake a second keeps the row honest without
    /// a touch; the ask stops as soon as the row is up, so browsing after a change costs nothing.
    #[cfg(target_os = "ios")]
    fn watch_photo_library(&mut self, ctx: &egui::Context) {
        if self.importing {
            return;
        }
        if self.photo_changes.accept(photos::library_changes()) {
            if photos::access().can_read() {
                if let Some(sentence) = Self::library_change_notice(self.ui.photo_changed) {
                    self.ui.photo_changed = true;
                    self.ui.notice(sentence);
                }
            } else {
                self.ui.photo_changed = false;
                self.ui.photo_more = false;
            }
            ctx.request_repaint();
            return;
        }
        if !self.ui.photo_changed {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    /// The clause a reload earns after its page: nothing when every preview still has its photo,
    /// and the count of the previews that went when the person deleted photos in Photos. It is a
    /// clause, not a sentence, because it rides on the page's own notice.
    fn prune_clause(removed: u32) -> Option<String> {
        if removed == 0 {
            return None;
        }
        let n = i18n::count(u64::from(removed));
        Some(i18n::fmt("; removed {n} photo(s) your library no longer has", &[("n", &n)]))
    }

    /// Remove the previews of photos the library no longer holds: the cache's names the library's
    /// own list does not carry. No list — a build with no PhotoKit, no read access, no newest page
    /// this process — removes nothing, and so does a list this build could not parse.
    fn reconcile_previews(&self) -> u32 {
        #[cfg(target_os = "ios")]
        {
            let Some(names) = photos::library_names() else {
                return 0;
            };
            let directory = places::photo_import_dir(&self.data_dir);
            match photos_cache::prune(&directory, &names) {
                Ok(pruned) => pruned.removed,
                Err(_) => 0,
            }
        }
        #[cfg(not(target_os = "ios"))]
        {
            0
        }
    }

    /// Read the library again because the person asked for it: the pull over the grid on a phone
    /// with no Photos answer, and the More row's reload after a change. The newest page is the one
    /// `Add photos` starts, so a derivative the phone already holds is overwritten rather than
    /// duplicated; paging restarts at the newest photos because the saved cursor names a library
    /// that is no longer the one on the phone. A refused or revoked permission clears the offer
    /// instead of leaving a row that cannot keep its promise, and a page already running is left
    /// to finish: it holds the library's next list, and a second one would race it for the same
    /// directory. The app's own folders are readable on every phone, so they are rescanned before
    /// any of that: a Files-only phone's pull is that scan and nothing else.
    fn reload_photo_library(&mut self) {
        self.ui.photo_changed = false;
        // A page already running holds the library's next list; a second one would race it for
        // the same directory, so a pull during an import waits for that import to finish.
        if self.importing {
            self.ui.photo_more = false;
            return;
        }
        let changed = rescan_roots(&mut self.own_folders, places::photo_roots());
        if !changed.is_empty() {
            self.scan_roots(changed);
            self.reloading = true;
        }
        #[cfg(target_os = "ios")]
        {
            if !photos::access().can_read() {
                self.ui.photo_more = false;
                return;
            }
            self.import_cursor = None;
            let _ = photos_page::clear(&self.data_dir);
            self.import_photo_library();
            // A reload is the page that reconciles the cache: when it finishes, the previews of
            // photos the person deleted are removed. A pull that could not start a page (a
            // revoked permission) is not a reload.
            if self.importing {
                self.reloading = true;
            }
        }
    }

    /// Write a backup into the folder the phone exposes, without replacing an earlier one.
    fn back_up_library(&mut self) {
        let folder = backup::folder(&self.data_dir);
        match backup::export(self.sources.engine_mut(), &folder) {
            Ok(report) => {
                let files = i18n::count(report.files as u64);
                let name = report
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.ui.notice(i18n::fmt(
                    "Backed up {files} file(s) to {folder}",
                    &[("files", &files), ("folder", &name)],
                ));
            }
            Err(error) => self.ui.notice(error),
        }
    }

    /// Hand the chosen frames to the system's share sheet, as the viewer's overflow and the
    /// selection page ask. Local phone photos share directly from disk; remote computer photos
    /// open the three-rendition share sheet (Original, Full JPEG, Reduced JPEG) with exact sizes
    /// from `GET /rendition/<id>/sizes` (SL-J12 S7b).
    fn share_photos(&mut self, ids: &[sortlens_core::PhotoId]) {
        if self.sources.active() == ActiveSource::Server {
            let Some(&id) = ids.first() else {
                self.ui.notice(share::nothing());
                return;
            };
            if !self.link.token_held() {
                self.ui.notice(share::nothing());
                return;
            }
            let name = self.sources.engine().photo(id).map(|photo| photo.name.clone()).unwrap_or_default();
            self.share_choices = None;
            self.ui.share_sheet = Some(sortlens_ui::ShareSheetState::loading(id, name));
            self.link.fetch_rendition_sizes(id);
            return;
        }
        match share::share(self.sources.engine(), ids, &mut share::sheet) {
            Ok(report) => {
                let shared = i18n::count(report.paths.len() as u64);
                if report.missing > 0 {
                    let missing = i18n::count(report.missing as u64);
                    self.ui.notice(i18n::fmt(
                        "Shared {n} photo(s); {missing} had no readable file",
                        &[("n", &shared), ("missing", &missing)],
                    ));
                } else {
                    self.ui.notice(i18n::fmt("Shared {n} photo(s)", &[("n", &shared)]));
                }
            }
            Err(reason) => self.ui.notice(reason),
        }
    }

    fn share_choose_rendition(&mut self, photo_id: sortlens_core::PhotoId, kind: sortlens_ui::ShareRenditionKind) {
        let target_kind = match kind {
            sortlens_ui::ShareRenditionKind::Original => sortlens_remote::client::RenditionKind::Original,
            sortlens_ui::ShareRenditionKind::FullJpeg => sortlens_remote::client::RenditionKind::FullJpeg,
            sortlens_ui::ShareRenditionKind::ReducedJpeg => sortlens_remote::client::RenditionKind::ReducedJpeg,
        };
        let Some(sizes) = self.share_choices.as_ref().filter(|s| s.id == photo_id) else {
            return;
        };
        let Some(choice) = sizes.choices.iter().find(|c| c.kind == target_kind).cloned() else {
            return;
        };
        let name = sizes.name.clone();
        self.ui.share_sheet = Some(sortlens_ui::ShareSheetState {
            photo_id,
            name: name.clone(),
            phase: sortlens_ui::ShareSheetPhase::Downloading {
                kind,
                received: 0,
                total: Some(choice.bytes),
            },
        });
        self.link
            .download_share_choice(places::share_temp_dir(&self.data_dir), photo_id, name, choice);
    }

    fn refresh_downloaded_summary(&mut self) {
        let dir = places::documents_downloads_dir(&self.data_dir);
        self.ui.downloaded_bytes = copy::downloaded_bytes(&dir);
        self.ui.downloaded_count = copy::downloaded_count(&dir);
    }

    fn remove_downloaded_copies(&mut self) {
        let dir = places::documents_downloads_dir(&self.data_dir);
        match copy::remove_downloaded_copies(&dir) {
            Ok(removed) => {
                self.refresh_downloaded_summary();
                let n = i18n::count(removed.removed as u64);
                let size = i18n::size(removed.freed);
                self.ui.notice(i18n::fmt(
                    "Removed {n} downloaded copy(ies), freeing {size}",
                    &[("n", &n), ("size", &size)],
                ));
            }
            Err(error) => self.ui.notice_problem(error.to_string()),
        }
    }

    /// Unpack the newest verified backup, open the folder it unpacked as this phone's library,
    /// and keep the one that was open as the rollback folder; neither the previous library nor the
    /// archive is written.
    fn restore_library(&mut self) {
        let folder = backup::folder(&self.data_dir);
        // The folder's newest archive is read and checked before anything is offered: a damaged
        // file is a sentence, and an older backup that verifies is still a backup.
        let source = match backup::latest(&folder) {
            Ok(Some(source)) => source,
            Ok(None) => {
                self.ui.notice(i18n::tr("No backup file is in the phone's backup folder."));
                return;
            }
            Err(error) => {
                self.ui.notice(error);
                return;
            }
        };
        match backup::restore(&source, &folder) {
            Ok(report) => {
                // The restored folder is opened before it is recorded: a folder this app cannot
                // read is not made the one the next launch opens, and the library in hand stays
                // the one in hand.
                let engine = match Engine::open(&report.directory) {
                    Ok(engine) => engine,
                    Err(error) => {
                        self.ui.notice(i18n::fmt(
                            "The library could not be opened: {error}",
                            &[("error", &error.to_string())],
                        ));
                        return;
                    }
                };
                match backup::adopt(&self.data_dir, &report.directory) {
                    Ok(adopted) => {
                        self.sources.adopt_phone_library(engine);
                        self.remember_restored_library();
                        // The library the restore replaced is the rollback the Backup page names,
                        // so the row that reopens it is offered on the frame after the restore.
                        self.ui.phone_rollback = rollback_name(&self.data_dir);
                        let files = i18n::count(report.files as u64);
                        let name =
                            |path: &std::path::Path| path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                        self.ui.notice(i18n::fmt(
                            "Restored {files} file(s) into {folder} — that folder is the open library now; {previous} is kept as the rollback folder",
                            &[
                                ("files", &files),
                                ("folder", &name(&report.directory)),
                                ("previous", &name(&adopted.rollback)),
                            ],
                        ));
                    }
                    Err(error) => self.ui.notice(error),
                }
            }
            Err(error) => self.ui.notice(error),
        }
    }
    /// Reopen the folder the open library replaced as the library again, so the folder being left
    /// becomes the next rollback: the two-way swap a verified restore makes, in the other direction,
    /// and neither folder is written by it.
    fn reopen_rollback_library(&mut self) {
        // `backup::reopen` reads the record, opens the folder and swaps both files in that order: a
        // recorded folder this app cannot open leaves the record and the open library alone.
        match backup::reopen(&self.data_dir) {
            Ok(Some(reopened)) => {
                let adopted = reopened.adopted;
                self.sources.adopt_phone_library(reopened.engine);
                self.remember_restored_library();
                // The folder just left is what a second tap would reopen, so the row moves with it.
                self.ui.phone_rollback = rollback_name(&self.data_dir);
                let name = |path: &std::path::Path| places::folder_name(&path.to_string_lossy());
                self.ui.notice(i18n::fmt(
                    "Reopened {folder} — that folder is the open library now; {previous} is kept as the rollback folder",
                    &[("folder", &name(&adopted.library)), ("previous", &name(&adopted.rollback))],
                ));
            }
            Ok(None) => self.ui.notice(i18n::tr(
                "No rollback folder is recorded; a restore that replaces this library records one",
            )),
            Err(error) => self.ui.notice(error),
        }
    }

    /// Keep the source choice in step with a verified restore or a rollback, which adopt this
    /// phone's own library whatever was open before (SL-J11.3).
    ///
    /// The open library is this phone's one. A phone that was reading only the computer's library
    /// now has two configured — the pairing it already had and the library it just opened — so its
    /// mode becomes `Both`; an unpaired one is simply `Phone`. The pairing is not touched, and the
    /// choice is written only when it changed.
    fn remember_restored_library(&mut self) {
        let mode = if self.store.get().desktop.paired() {
            LibrarySource::Both
        } else {
            LibrarySource::Phone
        };
        if prefs::remember_sources(&mut self.store, mode, ActiveSource::Phone) {
            let _ = self.store.flush();
        }
        self.ui.library_source = match mode {
            LibrarySource::Phone => LibraryChoice::Phone,
            LibrarySource::Server => LibraryChoice::Server,
            LibrarySource::Both => LibraryChoice::Both,
        };
        self.ui.library_active = LibraryChoice::Phone;
    }

    /// Start a send the section asked for, unless the Wi-Fi-only choice forbids one on this link
    /// (SL-J11.6). The button already refuses a metered link; this is the second door, for a frame
    /// painted a moment before the phone changed networks.
    fn send_to_desktop(&mut self, ids: Vec<sortlens_core::PhotoId>, remove: bool) {
        if !network::allows(self.ui.send_wifi_only, network::kind()) {
            self.ui.notice(i18n::tr("Wi-Fi only is on; this send waits until you are on Wi-Fi"));
            return;
        }
        let items = send::items_for(&ids, self.sources.engine(), remove);
        if items.is_empty() {
            self.ui
                .notice(i18n::tr("Nothing to send: the chosen photos have no readable files"));
        } else {
            let n = i18n::count(items.len() as u64);
            self.ui.notice(i18n::fmt("Sending {n} photo(s) to the desktop…", &[("n", &n)]));
            self.link.send(items);
        }
    }

    /// Copy rows of the computer's library into this phone's own library (SL-J11.7).
    ///
    /// The rows are this phone's mirror of the computer's library, so the ids and keys travel on
    /// the same paired wire every other mirror read uses. The bytes land in a folder of the phone's
    /// own and a worker reads that folder into its catalog; the library on screen stays the
    /// computer's, because that is the library the run was chosen in.
    fn copy_to_phone(&mut self, ids: &[sortlens_core::PhotoId]) {
        self.copy_to_phone_run(ids, false);
    }

    /// The computer's photographs moved off it into this phone's own library (SL-J11.7's owner
    /// opt-in). The copy lands first and the computer then removes exactly the rows this phone
    /// proved; the page has already named the run and the computer's Trash.
    fn move_to_phone(&mut self, ids: &[sortlens_core::PhotoId]) {
        self.copy_to_phone_run(ids, true);
    }

    fn copy_to_phone_run(&mut self, ids: &[sortlens_core::PhotoId], remove: bool) {
        if self.sources.active() != ActiveSource::Server {
            // Only the computer's rows have somewhere to come from, and a stale action must not
            // pretend this phone's own library is a source.
            return;
        }
        if self.link.copying() {
            self.ui.notice(i18n::tr("A copy is already running"));
            return;
        }
        if !self.link.token_held() {
            return;
        }
        if !network::allows(self.ui.send_wifi_only, network::kind()) {
            self.ui
                .notice(i18n::tr("Wi-Fi only is on; this download waits until you are on Wi-Fi"));
            return;
        }
        let items: Vec<copy::Item> = ids
            .iter()
            .filter_map(|id| self.sources.engine().photo(*id))
            .map(|photo| copy::Item {
                id: photo.id,
                name: photo.name.clone(),
                key: photo.key,
            })
            .collect();
        if items.is_empty() {
            self.ui
                .notice(i18n::tr("Nothing to copy: the chosen photos have no readable files"));
            return;
        }
        let n = i18n::count(items.len() as u64);
        let dir = places::documents_downloads_dir(&self.data_dir);
        let library = backup::open_library(&self.data_dir);
        if remove {
            self.ui.notice(i18n::fmt("Moving {n} photo(s) off the computer…", &[("n", &n)]));
            self.link.move_photos(items, dir, library);
        } else {
            self.ui.notice(i18n::fmt("Copying {n} photo(s) from the computer…", &[("n", &n)]));
            self.link.copy(items, dir, library);
        }
        self.ui.download_progress = self.link.copy_progress();
    }

    /// The Wi-Fi-only switch moved (SL-J11.6): hold the answer in the frame's state and write it to
    /// the settings file, so the next launch holds the rule before it paints a frame.
    fn set_send_wifi_only(&mut self, on: bool) {
        self.ui.send_wifi_only = on;
        prefs::remember_wifi_only(&mut self.store, on);
        let _ = self.store.flush();
    }

    /// Open the library a source choice names and record the choice only once it opened
    /// (SL-J11.3). Settings' rows, the source chip and a merged row (SL-J11.7) all come through
    /// here, so the mode, the active source and the open catalog cannot answer differently.
    ///
    /// Returns whether the catalog in hand changed.
    fn switch_library(&mut self, ctx: &egui::Context, mode: LibraryChoice, active: LibraryChoice) -> bool {
        // The mode is a choice, not a connection: the catalog it names is opened first and the
        // choice written only once it opened, so a folder this app cannot read leaves the file's
        // answer and the engine in hand where they were.
        let (stored, open) = match mode {
            LibraryChoice::Phone => (LibrarySource::Phone, ActiveSource::Phone),
            LibraryChoice::Server => (LibrarySource::Server, ActiveSource::Server),
            LibraryChoice::Both => (
                LibrarySource::Both,
                match active {
                    LibraryChoice::Server => ActiveSource::Server,
                    LibraryChoice::Phone | LibraryChoice::Both => ActiveSource::Phone,
                },
            ),
        };
        match sources::choose_source(&mut self.sources, &mut self.store, stored, open) {
            Ok(report) => {
                self.ui.library_asked = true;
                self.ui.library_source = mode;
                self.ui.library_active = match report.to {
                    ActiveSource::Phone => LibraryChoice::Phone,
                    ActiveSource::Server => LibraryChoice::Server,
                };
                self.ui.notice(match report.to {
                    ActiveSource::Phone => i18n::tr("Reading this phone’s library"),
                    ActiveSource::Server => i18n::tr("Reading the computer’s library"),
                });
                // The library this phone is leaving keeps no textures (SL-J11.4): its folder
                // survives, so a return to it is a file read, but the memory its pictures held
                // goes back to the phone.
                self.forget_textures(&report);
                // The mirror the switch opened may be empty or older than the computer; a read
                // fills it and swaps the rows when it answers. A switch to this phone's library
                // asks for nothing.
                self.sync_mirror();
                // Back on this phone's library, the last copy's answer badges its cells (SL-J11.6)
                // without waiting for a send to ask the wire again.
                self.remember_mirror_held();
                // Switching onto the computer's library pre-registers every 8×8 hint in the
                // mirror so cells paint immediately before remote thumbnails arrive.
                self.register_mirror_hints();
                ctx.request_repaint();
                true
            }
            Err(error) => {
                self.ui
                    .notice(i18n::fmt("The library could not be opened: {error}", &[("error", &error)]));
                false
            }
        }
    }

    /// The merged timeline's door (SL-J11.7): read the library the shell is not reading and hand
    /// the page its rows.
    ///
    /// The read opens the other catalog for the length of one call and drops it again, so the
    /// library on screen keeps its cursors and held edits; a folder that cannot be read is the
    /// page's sentence rather than an empty list that would read as two empty libraries.
    fn open_merged_library(&mut self) {
        if !self.store.get().merged_timeline() {
            return;
        }
        match self.sources.merged_cards() {
            Ok(cards) => {
                self.ui.merge_rows = cards;
                self.ui.merge_error = None;
            }
            Err(error) => {
                self.ui.merge_rows.clear();
                self.ui.merge_error = Some(error);
            }
        }
        // The page covers Settings, where its door is; a back returns to that section rather than
        // to a second heading over the same rows.
        self.ui.settings_open = false;
        self.ui.merge_open = true;
    }

    /// Show a merged row (SL-J11.7): the library it is shown from is opened first when the shell
    /// is reading the other one, and the photograph is then asked for by its content key.
    fn open_merged_row(&mut self, ctx: &egui::Context, key: u64) {
        let Some(card) = self.ui.merge_rows.iter().find(|row| row.key == key).cloned() else {
            return;
        };
        // The row names the copy that is shown: this phone's when it holds one, the computer's
        // otherwise.
        let target = if card.in_phone > 0 {
            ActiveSource::Phone
        } else {
            ActiveSource::Server
        };
        if self.sources.active() != target {
            let active = match target {
                ActiveSource::Phone => LibraryChoice::Phone,
                ActiveSource::Server => LibraryChoice::Server,
            };
            if !self.switch_library(ctx, LibraryChoice::Both, active) {
                return;
            }
        }
        let Some(photo) = self.sources.engine().all_photos().into_iter().find(|photo| photo.key == key) else {
            self.ui.merge_open = false;
            self.ui.notice(i18n::tr("That photograph is no longer in the library"));
            return;
        };
        self.ui.pending_open = Some(photo.id);
        self.ui.merge_open = false;
    }

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        // The computer's library takes none of this phone's own library actions (SL-J11.3).
        if let Some(sentence) = phone_only_refusal(self.sources.active(), &action) {
            self.ui.notice(i18n::tr(sentence));
            return;
        }
        // Every appearance or order choice is written to the document before it is shown, so the
        // next launch opens the way this one ended: the OS may end the process at any moment, and
        // `tick` is what saves on a debounce (the desktop's own rule).
        prefs::record(&mut self.store, &action);
        match action {
            Action::SetTheme(kind) => {
                // A tapped preset is the person's own choice, so the phone's light/dark setting
                // stops overriding it until the Settings row asks for it again.
                self.ui.theme_follows_system = false;
                // The panels paint from the shell's copy of the preset, not from the context's
                // visuals: without this the phone keeps the old colours until it is relaunched.
                if kind != self.ui.theme {
                    self.ui.apply_theme(ctx, kind);
                    ctx.request_repaint();
                }
            }
            Action::FollowSystemAppearance => {
                // `record` has already written `theme = "system"`, so the resolve below reads the
                // file rather than a value this arm guessed.
                self.ui.theme_follows_system = true;
                let kind = appearance::resolve(&self.store.get().appearance.theme, appearance::style());
                if kind != self.ui.theme {
                    self.ui.apply_theme(ctx, kind);
                    ctx.request_repaint();
                }
            }
            Action::SetLibrarySource { mode, active } => {
                self.switch_library(ctx, mode, active);
            }
            Action::SetDensity(density) => {
                // The density the person just chose is the answer again, so a pinch's column count
                // from earlier in the session stops overriding it.
                self.ui.phone_columns = None;
                self.ui.density = density;
            }
            Action::SetGrid(mode) => self.ui.grid_mode = mode,
            Action::SetMotion(motion) => self.ui.motion = motion,
            Action::SetLanguage(_) => {
                // `prefs::record` has already saved the code and the shell switched `i18n::current()`;
                // apply text direction immediately so RTL/LTR flips on this frame.
                i18n::apply_direction(ctx);
                ctx.request_repaint();
            }
            Action::SetSort(sort) => self.ui.sort = sort,
            Action::Notice(text) => self.ui.notice(text),
            Action::PickFolder => self.add_device_photos(),
            Action::Rescan(root) => match self.sources.engine_mut().begin_scan(root.clone()) {
                Ok(()) => {
                    let folder = places::folder_name(&root);
                    self.ui.notice(i18n::fmt("Rescanning {folder}…", &[("folder", &folder)]));
                }
                Err(error) => self.ui.notice(error.to_string()),
            },
            Action::RemoveRoot(root) => match self.sources.engine_mut().remove_root(&root) {
                Ok(count) => {
                    let n = i18n::count(count as u64);
                    let folder = places::folder_name(&root);
                    self.ui
                        .notice(i18n::fmt("Removed {n} photos from {folder}", &[("n", &n), ("folder", &folder)]));
                }
                Err(error) => self.ui.notice(error.to_string()),
            },
            Action::StartSuggest => match self.sources.engine_mut().begin_batch_suggest() {
                Ok(0) => self.ui.notice(i18n::tr("Nothing to suggest: the library is empty")),
                Ok(count) => {
                    let n = i18n::count(count as u64);
                    self.ui.notice(i18n::fmt("Looking at {n} photo(s)…", &[("n", &n)]));
                }
                Err(error) => self.ui.notice(error.to_string()),
            },
            Action::CancelSuggest => self.sources.engine_mut().cancel_batch(),
            Action::ClearSuggest => self.sources.engine_mut().clear_batch(),
            Action::AcceptSuggestion(id, tag) => match self.sources.engine_mut().accept_suggestion(id, &tag) {
                Ok(true) => self.ui.notice(i18n::fmt("Tagged “{tag}”", &[("tag", &tag)])),
                Ok(false) => self.ui.notice(i18n::fmt("Already tagged “{tag}”", &[("tag", &tag)])),
                Err(error) => self.ui.notice(error.to_string()),
            },
            Action::SetPack(name, on) => {
                if let Err(error) = self.sources.engine_mut().set_pack(&name, on) {
                    self.ui.notice(error.to_string());
                }
            }
            Action::UndoMove(id) => match self.sources.engine_mut().undo_move(id) {
                Ok(count) => {
                    self.ui.move_receipt = None;
                    let n = i18n::count(count as u64);
                    self.ui.notice(i18n::fmt("Put {n} photo(s) back", &[("n", &n)]));
                }
                Err(error) => self.ui.notice(error.to_string()),
            },
            Action::SendPair {
                host,
                port,
                code,
                fingerprint,
            } => match send::typed_pin(&fingerprint) {
                Ok(pin) => {
                    self.link.pair(&host, port, &code, pin);
                    self.ui.notice(i18n::tr("Pairing with the desktop…"));
                }
                Err(reason) => self.ui.notice(fingerprint_reason(&reason)),
            },
            Action::SendTest { host, port, fingerprint } => match send::typed_pin(&fingerprint) {
                Ok(pin) => {
                    self.link.test(&host, port, pin);
                    let port = port.to_string();
                    self.ui
                        .notice(i18n::fmt("Testing {host}:{port}…", &[("host", &host), ("port", &port)]));
                }
                Err(reason) => self.ui.notice(fingerprint_reason(&reason)),
            },
            Action::SendDiscover => match self.link.discover(std::time::Duration::from_millis(1200)) {
                Ok(()) => self.ui.notice(i18n::tr("Looking for a desktop on this network…")),
                Err(reason) => self.ui.notice(reason),
            },
            Action::SendForget => {
                self.link.forget();
                self.save_link();
                self.ui.forget_on_server();
                self.ui
                    .notice(i18n::tr("The desktop is forgotten; pairing again needs a fresh code"));
            }
            Action::SendRevoke => {
                // The revocation names the token the link holds now, on the paired wire; the
                // answer is polled in `poll_link`, and only then does the pairing leave the phone.
                if self.link.token_held() {
                    self.link.revoke();
                    self.ui.notice(i18n::tr("Asking the desktop to forget this phone…"));
                }
            }
            Action::Backup => self.ui.phone_backup = true,
            Action::BackupNow => self.back_up_library(),
            Action::RestoreBackupNow => self.restore_library(),
            Action::ReopenRollbackLibrary => self.reopen_rollback_library(),
            Action::SharePhotos(ids) => self.share_photos(&ids),
            Action::CopyToPhone(ids) => self.copy_to_phone(&ids),
            Action::MoveToPhone(ids) => self.move_to_phone(&ids),
            Action::ViewOriginal(id) => self.start_view_original(ctx, id),
            Action::CancelViewOriginal(id) => self.cancel_view_original(ctx, id),
            Action::ShareChooseRendition { photo_id, kind } => self.share_choose_rendition(photo_id, kind),
            Action::ShareCancel => {
                self.link.cancel_share();
                self.share_choices = None;
                self.ui.share_sheet = None;
                self.ui.notice(i18n::tr("Share cancelled"));
            }
            Action::DownloadCancel => {
                self.link.cancel_copy();
                self.ui.notice(i18n::tr("Stopping the download…"));
            }
            Action::RemoveDownloadedCopies => self.remove_downloaded_copies(),
            Action::ClearLocalData => {
                // The link owns the token, the pinned fingerprint and the kept remote page;
                // forgetting it writes the emptied address and drops the vault's pair. The
                // document keeps the appearance and the installation id, and the cache is the
                // thumbnail store: the imported derivatives are the library's own files, not a
                // cache to delete under rows that still point at them.
                self.link.forget();
                self.save_link();
                self.ui.forget_on_server();
                prefs::clear_local_data(&mut self.store);
                let _ = self.store.flush();
                let _ = sortlens_thumbs::Cache::new(places::cache_dir(&self.data_dir)).clear();
                // The computer's pictures are a cache too (SL-J11.4): the desktop can send them
                // again, and the phone keeps nothing of a library it no longer pairs with.
                let _ = sortlens_thumbs::Cache::new(places::mirror_cache_dir(&self.data_dir)).clear();
                self.mirror_thumbs.drop_textures();
                self.mirror_grid.clear();
                self.mirror_focus.clear();
                self.mirror_viewer_active = None;
                self.ui.viewer_original.clear();
                let _ = photos_page::clear(&self.data_dir);
                // The cleared choices are defaults, and the shell is still holding the old
                // ones. The theme is the appearance choice `clear_local_data` keeps, so its
                // follow flag survives the reset while density, layout, motion, order, columns
                // and the searches go back.
                let follows_system = self.ui.theme_follows_system;
                PhonePrefs::default().apply(&mut self.ui);
                self.ui.theme_follows_system = follows_system;
                // The pairing is gone, so the computer's library is no longer a configured source:
                // the shell reads this phone's own catalog again (SL-J11.3).
                if self.sources.active() != ActiveSource::Phone
                    && let Err(error) = self.sources.switch(ActiveSource::Phone)
                {
                    self.ui
                        .notice(i18n::fmt("The library could not be opened: {error}", &[("error", &error)]));
                }
                // The shell's copy is what the two remember functions below compare against,
                // so a count or a search list left in it would be written straight back.
                self.ui.recent_searches.clear();
                self.ui.phone_columns = None;
                self.ui.send = self.link.surface();
                self.ui.settings_open = false;
                self.ui.notice(i18n::tr("Cleared this phone’s caches and saved choices"));
            }
            Action::SendToDesktop(ids, remove) => self.send_to_desktop(ids, remove),
            Action::SetSendWifiOnly(on) => self.set_send_wifi_only(on),
            Action::SetMergedTimeline(on) => {
                // The switch is the person's alone (SL-J11.7): recorded here, and switched off
                // closes the page it opened rather than leaving a list the opt-in no longer
                // covers on the glass behind Settings.
                if prefs::remember_merged(&mut self.store, on) {
                    let _ = self.store.flush();
                }
                self.ui.merge_enabled = self.store.get().merged_timeline();
                if !on {
                    self.ui.merge_open = false;
                }
            }
            Action::OpenMergedLibrary => self.open_merged_library(),
            Action::OpenMergedRow(key) => self.open_merged_row(ctx, key),
            Action::SendCancel => {
                self.link.cancel();
                self.ui.notice(i18n::tr("Stopping the send…"));
            }
            Action::SendBrowse => {
                // Opening the screen reads the desktop's first page; the screen says so while it
                // waits, and a refusal is a sentence on it rather than an empty desktop.
                if self.link.token_held() {
                    // The page the desktop answers is the grid's question: the phone's filter and
                    // sort travel with the read (never the phone's own root or folder), and a page
                    // already holding that question is not read a second time.
                    let filter = self.ui.remote_filter();
                    let sort = self.ui.sort;
                    if !self.link.page_matches(&filter, sort) {
                        self.link.read_page(0, send::REMOTE_PAGE_LIMIT, &filter, sort);
                    }
                    self.ui.phone_shelf = true;
                } else {
                    self.ui.phone_shelf = false;
                }
            }
            Action::SendBrowseMore => {
                let next = self.link.page().and_then(|page| page.next_offset());
                if let (Some(offset), true) = (next, self.ui.phone_shelf) {
                    // The next page is the same question: appending rows from another filter
                    // would splice two libraries into one screen.
                    let filter = self.ui.remote_filter();
                    let sort = self.ui.sort;
                    self.link.read_page(offset, send::REMOTE_PAGE_LIMIT, &filter, sort);
                }
            }
            Action::SendThumbnail(id) => {
                self.link.want_thumbnail(sortlens_core::PhotoId(id));
            }
            Action::OpenRemotePhoto(id) => {
                // The desktop's row becomes the phone's viewer, and the host reads the preview the
                // viewer's edge needs. The shelf stays underneath, so back returns to the same page.
                self.ui.open_remote_photo(id);
                if self.ui.phone_remote_photo.as_ref().is_some_and(|view| view.id == id) {
                    self.link.read_preview(sortlens_core::PhotoId(id));
                }
            }
            Action::RateRemote(id, stars) => {
                // The viewer paints the desktop's answer, not the tap: the write only starts
                // when the shell opened a bar for this row and nothing else is in flight, and
                // `poll_annotation` hands the desktop's own answer straight back to it. A
                // desktop that cannot be reached holds the change instead of dropping it.
                if self.ui.remote_annotation_started(id) {
                    let outcome = self.link.write_rating(sortlens_core::PhotoId(id), stars);
                    self.remote_answered(id, outcome);
                }
            }
            Action::FlagRemote(id, flag) => {
                if self.ui.remote_annotation_started(id) {
                    let outcome = self.link.write_flag(sortlens_core::PhotoId(id), flag);
                    self.remote_answered(id, outcome);
                }
            }
            Action::LabelRemote(id, label) => {
                if self.ui.remote_annotation_started(id) {
                    let outcome = self.link.write_label(sortlens_core::PhotoId(id), label);
                    self.remote_answered(id, outcome);
                }
            }
            Action::KeywordRemote(id, tag, add) => {
                // A blank word is not a write, so the bar is never left saying it is saving for
                // one the desktop would refuse.
                if tag.trim().is_empty() {
                    return;
                }
                if self.ui.remote_annotation_started(id) {
                    let outcome = self.link.write_keyword(sortlens_core::PhotoId(id), tag, add);
                    self.remote_answered(id, outcome);
                }
            }
            Action::RemoteInfo => {
                self.ui.remote_info_toggle();
            }
            Action::AddToCollectionRemote(ids, collection) => self.collection_write(&ids, collection),
            Action::RenameTagRemote(from, to) => self.tag_write(send::TagWrite::Renamed { from, to }),
            Action::DeleteTagRemote(tag) => self.tag_write(send::TagWrite::Deleted(tag)),
            Action::CullApplyRemote(mode, ids) => self.cull_write(mode, &ids),
            // The way back from a batch the computer applied (SL-J11.5): the id is the computer's
            // own, answered by the delete, so the undo names exactly this page's Apply.
            Action::RestoreRemoteBatch(batch) => self.restore_remote_batch(batch),
            Action::LoadMorePhotos => self.load_more_photos(),
            Action::ReloadPhotoLibrary => self.reload_photo_library(),
            Action::CancelPhotoImport => {
                // The bridge stops at the next request or write; the host collects the answer in
                // `poll_import` and leaves the cursor alone. A cancel that arrives after the page
                // already finished is harmless: the finished answer is still the true one.
                if self.importing {
                    photos::cancel();
                    self.ui.notice(i18n::tr("Stopping the import…"));
                }
            }
            // The desktop's file dialogs, its sync server and its settings file have no phone
            // counterpart yet; each is named so a tap is never silent.
            _ => self.ui.notice(i18n::tr("That is not available on the phone yet")),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // The online Places map draws through egui-wgpu, and the host is the only owner of that
        // renderer. The shell keeps the handle for the frames that need it; without one — a device
        // whose GPU could not be asked for wgpu, say — the Places map stays on its credited offline
        // land, which is why the handle is optional rather than required.
        self.ui.places_render.set(frame.wgpu_render_state());
        let ctx = ui.ctx().clone();
        // The Photos export and the queued folder scans are the app's own work between frames; the
        // shell only paints and polls the engine's scan result.
        #[cfg(target_os = "ios")]
        self.poll_access(&ctx);
        // Before the frame paints, so a light/dark change lands on the first pass that sees it.
        self.poll_appearance(&ctx);
        self.poll_back(&ctx);
        self.poll_pairing_link(&ctx);
        self.poll_activation(&ctx);
        self.poll_import(&ctx);
        // After the page is collected, so a change heard while it ran is reported once the page that
        // fetched the library before the change has finished.
        #[cfg(target_os = "ios")]
        self.watch_photo_library(&ctx);
        self.start_next_scan();
        // The settings save on a debounce and the tick is what fires it; a phone that went idle
        // after a tap would otherwise hold the change in memory until the OS ends the process.
        let tick = self.store.tick(std::time::Instant::now());
        if let Some(deadline) = tick.next_deadline {
            ctx.request_repaint_after(deadline.saturating_duration_since(std::time::Instant::now()));
        }
        if let Some(count) = self.sources.engine_mut().poll_batch() {
            let n = i18n::count(count as u64);
            self.ui.notice(i18n::fmt("{n} photo(s) have something to suggest", &[("n", &n)]));
            ctx.request_repaint();
        }
        if self.sources.engine().batch_progress().is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        self.poll_link(&ctx);
        // The window is the whole screen, and iOS paints its status bar and home indicator over
        // it. Everything the shell lays out goes in the part a person can see, and the reserved
        // strips are painted as the bars' chrome so the screen does not end in black bands.
        let insets = ui.input(|input| input.safe_area_insets());
        let keyboard = keyboard::inset();
        let layout = layout_insets(insets, keyboard);
        let screen = ui.max_rect();
        self.ui.safe_bottom = layout.0.bottom.max(0.0);
        let tokens = self.ui.theme.tokens();
        ui.painter().rect_filled(screen, 0, tokens.bg);
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(content_rect(screen, layout)));
        // The library on screen decides which cache paints (SL-J11.4): this phone's own pictures are
        // decoded from its files, the computer's arrive over the paired wire, and neither cache ever
        // holds a tier made for the other machine's photographs.
        let thumbs = if self.sources.active() == ActiveSource::Server {
            &mut self.mirror_thumbs
        } else {
            &mut self.thumbs
        };
        // The reconnect wait (SL-J11.8) is read on this frame, which is the one about to paint it:
        // the host's clock moves between frames, and a chip that said an old wait would date itself.
        let prefs = self.store.get();
        self.ui.library_retry = library_retry(
            self.mirror_retry.wait_from(std::time::Instant::now()),
            prefs.library_source().reads_server(),
            prefs.desktop.paired(),
            self.link.token_held(),
        );
        let actions = sortlens_ui::show(&mut content, &mut self.ui, self.sources.engine_mut(), thumbs);
        self.ask_mirror(&ctx);
        // The strips are the bars' chrome, painted after the shell because only the frame just painted
        // says whether a photograph owns the screen: under one they are the picture's own black, so the
        // field runs to the phone's edges instead of ending in two bar-coloured bands.
        let strip = if self.ui.photo_field() {
            egui::Color32::BLACK
        } else {
            tokens.chrome
        };
        for band in safe_bands(screen, insets) {
            ui.painter().rect_filled(band, 0, strip);
        }
        for action in actions {
            self.apply(&ctx, action);
        }
        // The search screen's recents are shell state, but a phone may keep them nowhere but its
        // own settings file: a commit or a Clear is written here, on the frame that made it.
        prefs::remember_searches(&mut self.store, &self.ui.recent_searches);
        // The grid's pinched column count is the same kind of choice: state the shell owns, kept
        // nowhere but the settings file, written on the frame the gesture changed it.
        prefs::remember_columns(&mut self.store, self.ui.phone_columns);
        self.flush_held_import_notice(&ctx);
    }

    /// Every change is appended to the catalog's log as it is made, so the phone loses nothing when
    /// the OS ends the process; this only pushes the buffered tails out on a clean exit.
    fn on_exit(&mut self) {
        let _ = self.sources.engine_mut().close();
        let _ = self.store.flush();
    }
}

/// The sentence a fingerprint the wire cannot use gets, in the reader's language. The reason
/// comes from the wire's own parser, so a person is told what is wrong with the digits they
/// pasted rather than only that pairing failed.
fn fingerprint_reason(reason: &str) -> String {
    i18n::fmt("That fingerprint is not a SHA-256 digest: {reason}", &[("reason", reason)])
}

impl App {
    /// Give the library this phone is leaving its memory back (SL-J11.4): the folder survives, so a
    /// return to it is a file read, but the textures its pictures held do not stay beside the one
    /// the shell now paints.
    fn forget_textures(&mut self, report: &crate::sources::SwitchReport) {
        if report.from == report.to {
            return;
        }
        match report.from {
            ActiveSource::Phone => self.thumbs.drop_textures(),
            ActiveSource::Server => {
                self.mirror_thumbs.drop_textures();
                self.mirror_grid.clear();
                self.mirror_focus.clear();
                self.mirror_visible.clear();
                self.mirror_viewer_active = None;
                self.ui.viewer_original.clear();
                self.link.cancel_all_thumbnails();
                self.link.cancel_viewer();
                let _ = self.link.cancel_original();
            }
        }
    }

    /// Put the computer's painted cells on the paired wire's priority pipeline (SL-J11.4, SL-J12 S3)
    /// and drive the viewer's ladder (`Preview` 1024 -> `Full` 2048 on zoom, idle neighbour
    /// prefetch, cancel on swipe, SL-J12 S6). Plain viewing never asks for `/original`.
    fn ask_mirror(&mut self, ctx: &egui::Context) {
        if self.sources.active() != ActiveSource::Server {
            return;
        }
        if self.ui.viewer_active != self.mirror_viewer_active {
            self.mirror_viewer_active = self.ui.viewer_active;
            match self.mirror_viewer_active {
                Some(active) => self.link.swipe_viewer(active),
                None => self.link.cancel_viewer(),
            }
            if let Some(progress) = self.link.original_progress()
                && Some(progress.id) != self.mirror_viewer_active
            {
                let _ = self.link.cancel_original();
            }
        }
        let visible = self.mirror_thumbs.take_visible_remote();
        let wants = self.mirror_thumbs.take_remote_wants(MIRROR_WANTS_PER_FRAME);
        let prefetch_ids: Vec<sortlens_core::PhotoId> = wants
            .iter()
            .filter(|want| !want.visible && !send::wants_preview(want.size))
            .map(|want| want.id)
            .collect();
        if !visible.is_empty() && visible != self.mirror_visible {
            let direction = detect_scroll_direction(&self.mirror_visible, &visible, self.mirror_scroll);
            self.mirror_scroll = direction;
            self.mirror_visible.clone_from(&visible);
            for cancelled in self.link.set_thumbnail_viewport(&visible, &prefetch_ids, direction) {
                self.mirror_grid.remove(&cancelled);
            }
        }
        let mut prefetch_distance = 0_usize;
        for want in wants {
            if send::wants_preview(want.size) {
                self.ask_mirror_viewer_want(ctx, want);
                continue;
            }
            // If the link already holds this decoded thumbnail in memory, upload it straight to
            // the mirror cache without asking the wire again.
            if let Some(held) = self.link.thumbnail(want.id).cloned() {
                self.link.record_thumbnail_cache_hit();
                self.keep_mirror_picture(ctx, want.key, want.size, &held);
                continue;
            }
            let distance = if want.visible {
                let pos = visible.iter().position(|id| *id == want.id).unwrap_or(0);
                match self.mirror_scroll {
                    send::ScrollDirection::Forward => pos,
                    send::ScrollDirection::Backward => visible.len().saturating_sub(1).saturating_sub(pos),
                }
            } else {
                let d = prefetch_distance;
                prefetch_distance += 1;
                d
            };
            if self.link.want_thumbnail_priority(want.id, want.visible, distance, false) {
                self.mirror_grid.insert(want.id, (want.key, want.size));
            }
        }
        if self.link.thumbnails_busy() || self.link.viewer_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    /// Route one viewer-sized remote want (`Preview` 1024 or `Full` 2048) onto the viewer ladder.
    fn ask_mirror_viewer_want(&mut self, ctx: &egui::Context, want: sortlens_ui::RemoteWant) {
        let tier = send::ViewerTier::from_edge(want.size);
        if let Some(held) = self.link.viewer_cached(want.id, tier).cloned() {
            self.keep_mirror_picture(ctx, want.key, want.size, &held);
            return;
        }
        if want.visible {
            if self.link.read_viewer_tier(want.id, tier) {
                self.mirror_focus.insert((want.id, tier), (want.key, want.size));
            }
        } else if self.link.prefetch_viewer_preview(want.id) {
            self.mirror_focus
                .insert((want.id, send::ViewerTier::Preview), (want.key, want.size));
        }
    }

    /// One viewer tier (`Preview` 1024 or `Full` 2048) decoded on a worker thread (SL-J12 S6):
    /// uploaded straight to the mirror texture cache without decoding on the UI thread.
    fn land_viewer_tier(&mut self, ctx: &egui::Context, answer: send::ViewerAnswer) {
        let entry = self
            .mirror_focus
            .remove(&(answer.id, answer.tier))
            .or_else(|| self.sources.engine().photo(answer.id).map(|photo| (photo.key, answer.tier.edge())));
        let Some((key, size)) = entry else {
            return;
        };
        match answer.outcome {
            send::ViewerOutcome::Decoded(thumb) => self.keep_mirror_picture(ctx, key, size, &thumb),
            send::ViewerOutcome::Refused(_) => self.mirror_thumbs.remote_refused(key),
        }
    }

    /// Begin an explicit "View original" streaming download for `id` (SL-J12 S6).
    fn start_view_original(&mut self, ctx: &egui::Context, id: sortlens_core::PhotoId) {
        if self.sources.active() != ActiveSource::Server {
            return;
        }
        let Some(photo) = self.sources.engine().photo(id).cloned() else {
            return;
        };
        let temp_dir = self.data_dir.join("original-tmp");
        if self.link.view_original(id, &photo.name, photo.size, &temp_dir) {
            self.ui.viewer_original = sortlens_ui::ViewerOriginalState {
                photo_id: Some(id),
                downloading: Some((0, photo.size)),
                texture: None,
                note: None,
            };
            ctx.request_repaint();
        }
    }

    /// Cancel an explicit "View original" download requested by the viewer chrome (SL-J12 S6).
    fn cancel_view_original(&mut self, ctx: &egui::Context, id: sortlens_core::PhotoId) {
        let _ = self.link.cancel_original();
        if self.ui.viewer_original.photo_id == Some(id) {
            self.ui.viewer_original.downloading = None;
        }
        self.ui.notice(i18n::tr("Cancelled downloading the original"));
        ctx.request_repaint();
    }

    /// Poll completed viewer tiers (`Preview` / `Full`), legacy shelf previews, and explicit
    /// "View original" progress & outcomes (SL-J12 S6).
    fn poll_viewer_tiers(&mut self, ctx: &egui::Context) {
        while let Some(answer) = self.link.poll_viewer() {
            self.land_viewer_tier(ctx, answer);
            ctx.request_repaint();
        }
        self.poll_viewer_original(ctx);
        while let Some(answer) = self.link.poll_preview() {
            self.land_wire_preview(ctx, answer);
            ctx.request_repaint();
        }
    }

    /// Poll progress and completion for an explicit "View original" fetch (SL-J12 S6).
    fn poll_viewer_original(&mut self, ctx: &egui::Context) {
        if let Some(progress) = self.link.original_progress() {
            if self.ui.viewer_active == Some(progress.id) {
                self.ui.viewer_original.photo_id = Some(progress.id);
                self.ui.viewer_original.downloading = Some((progress.done, progress.total));
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        while let Some(outcome) = self.link.poll_original() {
            match outcome {
                send::OriginalOutcome::Decoded { id, picture } => {
                    if self.ui.viewer_active == Some(id) {
                        let image =
                            egui::ColorImage::from_rgba_unmultiplied([picture.width as usize, picture.height as usize], &picture.rgba);
                        let texture = ctx.load_texture(format!("original-{}", id.value()), image, egui::TextureOptions::LINEAR);
                        self.ui.viewer_original = sortlens_ui::ViewerOriginalState {
                            photo_id: Some(id),
                            downloading: None,
                            texture: Some(texture),
                            note: None,
                        };
                    }
                }
                send::OriginalOutcome::FallbackToFull { id, .. } => {
                    if self.ui.viewer_active == Some(id) {
                        self.ui.viewer_original.photo_id = Some(id);
                        self.ui.viewer_original.downloading = None;
                        self.ui.viewer_original.texture = None;
                        self.ui.viewer_original.note =
                            Some(i18n::tr("Showing the full preview because this phone cannot decode the original format.").to_owned());
                        // Request `Tier::Full` (2048 px) as the clear fallback when not already resident.
                        if let Some(photo) = self.sources.engine().photo(id).cloned()
                            && self.mirror_thumbs.texture(photo.key, send::FULL_EDGE).is_none()
                            && self.link.read_viewer_tier(id, send::ViewerTier::Full)
                        {
                            self.mirror_focus.insert((id, send::ViewerTier::Full), (photo.key, send::FULL_EDGE));
                        }
                    }
                }
                send::OriginalOutcome::Cancelled { id } => {
                    if self.ui.viewer_original.photo_id == Some(id) {
                        self.ui.viewer_original.downloading = None;
                    }
                    self.ui.notice(i18n::tr("Cancelled downloading the original"));
                }
                send::OriginalOutcome::Failed { id, reason } => {
                    if self.ui.viewer_active == Some(id) {
                        self.ui.viewer_original.photo_id = Some(id);
                        self.ui.viewer_original.downloading = None;
                        self.ui.viewer_original.note = Some(i18n::fmt("Could not download the original: {reason}", &[("reason", &reason)]));
                    }
                }
            }
            ctx.request_repaint();
        }
    }

    /// One thumbnail a worker already decoded (SL-J12 S3): uploaded straight to the GPU without
    /// touching any decoder on the UI thread, and kept beside the mirror's own catalog so the next
    /// launch paints it without the wire.
    fn land_wire_thumbnail(&mut self, ctx: &egui::Context, id: sortlens_core::PhotoId, thumb: &sortlens_thumbs::Thumbnail) {
        if let Some((key, size)) = self.mirror_grid.remove(&id) {
            self.keep_mirror_picture(ctx, key, size, thumb);
            if let Some(texture) = self.mirror_thumbs.texture(key, size) {
                self.ui.remember_remote_thumb(id.value(), texture);
            }
        } else {
            let image = egui::ColorImage::from_rgba_unmultiplied([thumb.width as usize, thumb.height as usize], &thumb.rgba);
            let texture = ctx.load_texture(format!("remote-{}", id.value()), image, egui::TextureOptions::LINEAR);
            self.ui.remember_remote_thumb(id.value(), texture);
        }
    }

    /// One answer to the legacy remote shelf viewer's read (M8): painted, or the sentence the
    /// desktop gave.
    fn land_wire_preview(
        &mut self,
        ctx: &egui::Context,
        answer: Result<(sortlens_core::PhotoId, Vec<u8>), (sortlens_core::PhotoId, String)>,
    ) {
        match answer {
            Ok((id, bytes)) => match sortlens_thumbs::decode_image(&bytes, send::PREVIEW_EDGE) {
                Ok(preview) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied([preview.width as usize, preview.height as usize], &preview.rgba);
                    let texture = ctx.load_texture(format!("preview-{}", id.value()), image, egui::TextureOptions::LINEAR);
                    self.ui.remote_preview(id.value(), Ok(texture));
                }
                Err(error) => {
                    self.ui.remote_preview(id.value(), Err(error.to_string()));
                }
            },
            Err((id, reason)) => {
                self.ui.remote_preview(id.value(), Err(reason));
            }
        }
    }

    /// Keep one picture the computer sent: painted under the tier the cell asked for, written into
    /// the mirror's folder, and the folder trimmed every so often so it stays bounded in bytes.
    ///
    /// A folder that could not be written still painted the picture — the answer is in hand, and
    /// throwing it away would only make the cell ask again on the next frame.
    fn keep_mirror_picture(&mut self, ctx: &egui::Context, key: u64, size: u32, picture: &sortlens_thumbs::Thumbnail) {
        let _ = self.mirror_thumbs.put_remote(ctx, key, size, picture);
        self.mirror_kept = self.mirror_kept.wrapping_add(1);
        if self.mirror_kept.is_multiple_of(MIRROR_TRIM_EVERY) {
            let _ = self.mirror_thumbs.cache().enforce_budget(mirror::THUMB_BUDGET);
        }
    }

    /// Say what the import did after the page's scans have said what they indexed, so the notices
    /// arrive in the order the work happened and the person's last message is the one about their
    /// tap. A scan running — or a folder still queued behind it — keeps the sentence waiting (and
    /// the frames coming), because the frame that ends one scan starts the next and its `Indexing …`
    /// notice would replace the sentence a moment later.
    fn flush_held_import_notice(&mut self, ctx: &egui::Context) {
        if self.held_import_notice.is_none() {
            return;
        }
        if self.sources.engine().scan_progress().is_some() || self.deferred_roots.len() > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        if let Some(text) = self.held_import_notice.take() {
            self.ui.notice(text);
        }
    }

    /// Paint what one remote write did when the tap itself already knows: a started write is the
    /// shell's own in-flight state and `poll_annotation` will paint the stored fact, a held write
    /// says the phone is waiting for the desktop, and a refusal is the desktop's sentence.
    fn remote_answered(&mut self, id: u64, outcome: send::AnnotationOutcome) {
        match outcome {
            send::AnnotationOutcome::Started | send::AnnotationOutcome::Stored => {}
            send::AnnotationOutcome::Held => self.ui.remote_saved(id, &RemoteSaved::Held),
            send::AnnotationOutcome::Refused(reason) => self.ui.remote_saved(id, &RemoteSaved::Refused(reason)),
        }
    }

    /// Ask the computer to file a collection membership, because its mirror is the library on
    /// screen (SL-J11.5): the copy is never written, and a refusal the link knows at once — an
    /// unpaired phone, an empty selection — is said now rather than on a later frame.
    fn collection_write(&mut self, ids: &[sortlens_core::PhotoId], collection: sortlens_core::CollectionId) {
        let outcome = self.link.add_to_collection(ids, collection);
        if let send::AnnotationOutcome::Refused(reason) = &outcome {
            let sentence = i18n::fmt("The collection was not changed: {reason}", &[("reason", reason)]);
            self.ui.notice_problem(sentence);
        }
    }

    /// Ask the computer to carry out the cull batch this phone staged (SL-J11.5). The page's own
    /// answer is the confirmation; a refusal the link knows at once — an unpaired phone — is said
    /// now rather than on a later frame. The ids are the page's staged rejects, so the computer
    /// moves the batch this person staged and not its own idea of one.
    fn cull_write(&mut self, mode: sortlens_ui::shell::DeleteMode, ids: &[sortlens_core::PhotoId]) {
        let word = match mode {
            sortlens_ui::shell::DeleteMode::Trash => "trash",
            sortlens_ui::shell::DeleteMode::TagOnly => "tag",
        };
        let ids: Vec<u64> = ids.iter().map(|id| id.0).collect();
        if let send::AnnotationOutcome::Refused(reason) = self.link.stage_cull(&ids, word) {
            self.ui.notice_problem(reason);
        }
    }

    /// Ask the computer to put one batch back (SL-J11.5). The batch id is the computer's own, from
    /// the delete's answer; a refusal the link knows at once — an unpaired phone — is said now
    /// rather than on a later frame. The answer itself lands in `poll_restored_culls`.
    fn restore_remote_batch(&mut self, batch: u64) {
        if let send::AnnotationOutcome::Refused(reason) = self.link.restore_cull(batch) {
            self.ui.notice_problem(reason);
        }
    }

    /// Read this frame's keyword-vocabulary answers (SL-J11.5) and say what the computer did.
    /// A stored write re-reads the mirror, because the word changed on the computer and the copy
    /// the screen paints must be the computer's again.
    fn poll_tag_answers(&mut self, ctx: &egui::Context) {
        while let Some((write, outcome)) = self.link.poll_tag_write() {
            match outcome {
                send::AnnotationOutcome::Stored => {
                    let said = match &write {
                        send::TagWrite::Renamed { from, .. } => i18n::fmt("Renamed #{tag} on the computer", &[("tag", from)]),
                        send::TagWrite::Deleted(tag) => i18n::fmt("#{tag} was deleted on the computer", &[("tag", tag)]),
                    };
                    self.ui.notice(said);
                    self.sync_mirror();
                    ctx.request_repaint();
                }
                send::AnnotationOutcome::Refused(reason) => {
                    self.ui
                        .notice_problem(i18n::fmt("The keyword was not changed: {reason}", &[("reason", &reason)]));
                    ctx.request_repaint();
                }
                // A vocabulary write is one-shot and is not held in pending.rs, so the link reports
                // a desktop it could not reach as a refusal; neither of these needs a sentence.
                send::AnnotationOutcome::Started | send::AnnotationOutcome::Held => {}
            }
        }
    }

    /// Ask the computer to change one keyword's vocabulary (SL-J11.5). The shell only sends this
    /// while the computer's library is open, and it sends the computer's own `tag.rename` or
    /// `tag.delete` rather than writing the copy: the answer is read back with the next sync.
    fn tag_write(&mut self, write: send::TagWrite) {
        if let send::AnnotationOutcome::Refused(reason) = self.link.write_tag(write) {
            self.ui.notice_problem(reason);
        }
    }

    /// Write the link's current pairing: the address to the settings document, the token to the
    /// platform's vault, where it survives the OS ending the process without sitting in the file.
    fn save_link(&mut self) {
        // Another computer (or none) answers the next refresh: the sequence this phone holds
        // belonged to the old pairing and names nothing the new one sent.
        self.mirror_seq = None;
        let (host, port, token, device) = self.link.config();
        let host = host.to_owned();
        let token = token.to_owned();
        let device = device.to_owned();
        // A pairing changes which computer this phone sends to, not whether it may spend a mobile
        // allowance doing it (SL-J11.6): the person's Wi-Fi-only choice rides through a save.
        let wifi_only = self.store.get().desktop.wifi_only;
        secret::remember(&self.data_dir, &mut self.store, &token);
        let fingerprint = self.link.pin().map(|pin| pin.to_string());
        secret::remember_pin(&self.data_dir, fingerprint.as_deref());
        self.store.update(move |prefs| {
            prefs.desktop = crate::prefs::DesktopPrefs {
                host,
                port,
                token: String::new(),
                device,
                tls: String::new(),
                wifi_only,
            };
        });
    }

    /// Apply the desktop's answer to a revocation (SL-J11.8): success means the row is gone, so
    /// the pairing leaves the phone too; a refusal leaves it in place and says why, because the
    /// token the desktop still holds is still valid there.
    fn apply_revoke(&mut self, answer: Result<(), String>, ctx: &egui::Context) {
        match answer {
            Ok(()) => {
                self.link.forget();
                self.save_link();
                self.ui.forget_on_server();
                self.ui
                    .notice(i18n::tr("The desktop forgot this phone; pairing again needs a fresh code"));
            }
            Err(reason) => self.ui.notice(i18n::fmt(
                "The desktop could not forget this phone: {reason}",
                &[("reason", &reason)],
            )),
        }
        ctx.request_repaint();
    }

    /// When the paired computer is asked for its catalogue: the growing wait after a refused
    /// read (SL-J11.8), or the refresh a mirror that landed is due on (SL-J11.4).
    ///
    /// The pending time is consumed before the ask so no frame starts a second read, and a source
    /// that no longer reads the computer — or a forgotten pairing, or a link with no token — has
    /// nothing to ask. The refresh is what keeps a phone left open on the computer's library
    /// current: without it the launch and the switch were the mirror's only two reads. A read is
    /// still a whole snapshot, because the wire has no change feed, so the interval is minutes.
    fn poll_mirror_clock(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        if !self.store.get().library_source().reads_server() || !self.store.get().desktop.paired() || !self.link.token_held() {
            self.mirror_retry.succeeded();
            self.mirror_refresh.stop();
            return;
        }
        let mut started = false;
        if !self.link.reading_snapshot() {
            if self.mirror_retry.due(now) {
                self.mirror_retry.taken();
                self.sync_mirror();
                started = true;
            } else if self.mirror_refresh.due(now) && self.mirror_retry.idle() {
                // One clock at a time: a read that is already scheduled for a refusal's wait
                // keeps the frame, and the refresh is asked for by the answer that lands.
                self.mirror_refresh.taken();
                self.sync_mirror();
                started = true;
            }
        }
        if let Some(wait) = self.mirror_refresh.wait_from(now) {
            ctx.request_repaint_after(wait);
        }
        if started {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    /// Collect the computer's answers to cull batches this phone staged (SL-J11.5): the files
    /// moved there, not on this phone's copy, and the count and batch id are the computer's own.
    fn poll_staged_culls(&mut self, ctx: &egui::Context) {
        while let Some(answer) = self.link.poll_staged_cull() {
            match answer.refusal {
                None => {
                    self.ui.notice(i18n::fmt(
                        "Applied {n} photo(s) on the computer",
                        &[("n", &i18n::count(answer.applied))],
                    ));
                    // The batch the computer filed is its own receipt (SL-J11.5): the id came back
                    // in the delete's answer, so the page can offer the one undo for this Apply.
                    if let Some(batch) = answer.batch {
                        self.ui.remote_receipt = Some(sortlens_ui::shell::RemoteReceipt {
                            batch,
                            mode: answer.mode,
                            applied: answer.applied,
                            failed: answer.failed,
                        });
                    }
                }
                Some(reason) => {
                    self.ui.notice_problem(reason);
                }
            }
            ctx.request_repaint();
        }
    }

    /// Collect the computer's answers to batches this phone asked it to put back (SL-J11.5). A
    /// refusal is the computer's own sentence — its bin may have been emptied — and the mirror is
    /// read again after a restore, because the flags the batch had restored changed on the computer.
    fn poll_restored_culls(&mut self, ctx: &egui::Context) {
        while let Some(answer) = self.link.poll_restored_cull() {
            match answer.refusal {
                None => {
                    self.ui.notice(i18n::fmt(
                        "Put {n} photo(s) back on the computer",
                        &[("n", &i18n::count(answer.restored))],
                    ));
                    if answer.restored > 0 {
                        self.sync_mirror();
                    }
                }
                Some(reason) => self
                    .ui
                    .notice_problem(i18n::fmt("The batch was not restored: {reason}", &[("reason", &reason)])),
            }
            ctx.request_repaint();
        }
    }

    /// The link's own answers between frames: a pairing that landed (its token is kept on the
    /// device, its reason is said), a finished run (its remove decisions handed to the library's
    /// audited delete path), and the surface the Settings section paints.
    /// The computer's photographs copied into this phone's own library (SL-J11.7): the bytes and
    /// the catalog's answer arrive together, so the receipt can say both. A failure the wire
    /// reported marks the computer away; a library that could not read the bytes does not,
    /// because the computer answered and the files are on this phone.
    fn poll_copy(&mut self, ctx: &egui::Context) {
        if let Some(progress) = self.link.copy_progress() {
            self.ui.download_progress = Some(progress);
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        let Some(answer) = self.link.poll_copy() else {
            return;
        };
        self.ui.download_progress = None;
        self.refresh_downloaded_summary();
        match answer {
            Ok(send::CopyAnswer {
                report,
                library_error,
                cancelled,
                removed,
            }) => {
                if cancelled {
                    self.ui.notice(i18n::tr("Download cancelled"));
                } else if let Some(removal) = removed {
                    // A move says what the computer did with the rows this phone proved, not what
                    // the copy did: the copy landing is what the removal was allowed to name.
                    match removal {
                        Ok(removal) => {
                            let moved = i18n::count(removal.applied);
                            if removal.applied == 0 {
                                self.ui
                                    .notice_problem(i18n::tr("The computer removed none of the photos; they are still on it"));
                            } else {
                                let mut line = i18n::fmt("Moved {n} photo(s) off the computer", &[("n", &moved)]);
                                if removal.failed > 0 {
                                    let failed = i18n::count(removal.failed);
                                    line.push_str(&i18n::fmt(", {n} failed", &[("n", &failed)]));
                                }
                                self.ui.notice(line);
                            }
                            // The batch is the computer's own receipt (SL-J11.7): its bin names
                            // exactly this move, and the receipt says the Trash it went to.
                            if let Some(batch) = removal.batch {
                                self.ui.remote_receipt = Some(sortlens_ui::shell::RemoteReceipt {
                                    batch,
                                    mode: "trash".to_owned(),
                                    applied: removal.applied,
                                    failed: removal.failed,
                                });
                            }
                        }
                        Err(reason) => self.ui.notice_problem(i18n::fmt(
                            "Copied to this phone, but the computer did not remove them: {reason}",
                            &[("reason", &reason)],
                        )),
                    }
                } else if report.failed > 0 {
                    let copied = i18n::count(report.copied.len() as u64);
                    let n = i18n::count(report.total() as u64);
                    self.ui.notice_problem(i18n::fmt(
                        "Copied {copied} of {n} photo(s) to this phone",
                        &[("copied", &copied), ("n", &n)],
                    ));
                } else if report.copied.is_empty() {
                    self.ui.notice(i18n::tr("Those photos are already on this phone"));
                } else {
                    let n = i18n::count(report.copied.len() as u64);
                    self.ui.notice(i18n::fmt("Copied {n} photo(s) to this phone", &[("n", &n)]));
                }
                if let Some(error) = library_error {
                    self.ui.notice_problem(i18n::fmt(
                        "The phone could not read the copied photos: {error}",
                        &[("error", &error)],
                    ));
                }
            }
            Err(error) => self
                .ui
                .notice_problem(i18n::fmt("The computer could not copy the photos: {error}", &[("error", &error)])),
        }
        ctx.request_repaint();
    }

    fn poll_share(&mut self, ctx: &egui::Context) {
        if let Some((photo_id, answer)) = self.link.poll_rendition_sizes()
            && self.ui.share_sheet.as_ref().is_some_and(|s| s.photo_id == photo_id)
        {
            match answer {
                Ok(sizes) => {
                    let rows = share::share_rows_from_sizes(&sizes);
                    self.ui.share_sheet = Some(sortlens_ui::ShareSheetState::from_choices(sizes.id, sizes.name.clone(), rows));
                    self.share_choices = Some(sizes);
                }
                Err(error) => {
                    if let Some(sheet) = self.ui.share_sheet.as_mut() {
                        sheet.phase =
                            sortlens_ui::ShareSheetPhase::Failed(i18n::fmt("Could not prepare share: {error}", &[("error", &error)]));
                    }
                }
            }
            ctx.request_repaint();
        }
        if let Some((photo_id, dp)) = self.link.share_download_progress()
            && let Some(sheet) = self.ui.share_sheet.as_mut()
            && sheet.photo_id == photo_id
            && let sortlens_ui::ShareSheetPhase::Downloading { kind, .. } = sheet.phase
        {
            sheet.phase = sortlens_ui::ShareSheetPhase::Downloading {
                kind,
                received: dp.received,
                total: dp.total,
            };
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        if let Some((photo_id, answer)) = self.link.poll_share_download() {
            match answer {
                Ok(temp_path) => {
                    if self.ui.share_sheet.as_ref().is_some_and(|s| s.photo_id == photo_id) {
                        self.ui.share_sheet = None;
                        self.share_choices = None;
                        if let Err(reason) = share::sheet_temp(&temp_path) {
                            self.ui.notice(reason);
                        }
                    } else {
                        let _ = std::fs::remove_file(&temp_path);
                    }
                }
                Err(error) => {
                    if let Some(sheet) = self.ui.share_sheet.as_mut()
                        && sheet.photo_id == photo_id
                    {
                        sheet.phase =
                            sortlens_ui::ShareSheetPhase::Failed(i18n::fmt("Could not prepare share: {error}", &[("error", &error)]));
                    }
                }
            }
            ctx.request_repaint();
        }
    }

    fn poll_link(&mut self, ctx: &egui::Context) {
        if let Some(answer) = self.link.poll_pair() {
            match answer {
                Ok((_, device)) => {
                    self.save_link();
                    self.ui
                        .notice(i18n::fmt("Paired with the desktop as {device}", &[("device", &device)]));
                }
                Err(reason) => self.ui.notice(i18n::fmt("Pairing failed: {reason}", &[("reason", &reason)])),
            }
            ctx.request_repaint();
        }
        if let Some(sentence) = self.link.poll_test() {
            self.ui.notice(sentence);
            ctx.request_repaint();
        }
        if let Some(answer) = self.link.poll_revoke() {
            self.apply_revoke(answer, ctx);
        }
        if self.link.poll_discover().is_some() {
            ctx.request_repaint();
        }
        // The computer's whole catalogue, read on a worker: the answer replaces the mirror the
        // Server source opens, and a refusal leaves the copy the phone already had (SL-J11.4).
        if let Some(answer) = self.link.poll_snapshot() {
            match answer {
                // The computer's edition is not the one this phone holds: replace the copy and
                // remember the sequence the replacement was taken at.
                Ok(SnapshotAnswer::Full { snapshot, seq }) => match self.sources.replace_mirror(&snapshot) {
                    Ok(synced) => {
                        self.mirror_seq = Some(seq);
                        let n = i18n::count(synced.photos as u64);
                        self.ui.notice(i18n::fmt("Synced {n} photo(s) from the computer", &[("n", &n)]));
                        // The write dates the copy, and the chip and Settings read that date rather
                        // than the sentence this frame raised (SL-J11.4). The fresh copy is also the
                        // newest answer to which of this phone's files the computer holds (SL-J11.6).
                        self.ui.library_synced = mirror::synced_at(&self.data_dir);
                        self.remember_mirror_held();
                        self.register_mirror_hints();
                        self.mirror_retry.succeeded();
                        // A mirror that landed is dated and then read again on its own clock
                        // (SL-J11.4), so a phone left open does not keep the rows it opened with.
                        self.mirror_refresh.succeeded(std::time::Instant::now());
                    }
                    Err(error) => self.ui.notice(i18n::fmt(
                        "The computer’s library could not be synced: {error}",
                        &[("error", &error)],
                    )),
                },
                // The computer's edition is still the one this phone holds: nothing is pulled and
                // nothing is rewritten, so a grid on the Server source keeps the rows, the
                // scroll and the open viewer it already had. Only the clocks move, so the next
                // refresh is scheduled exactly as a landed copy schedules it.
                Ok(SnapshotAnswer::Same { seq }) => {
                    self.mirror_seq = Some(seq);
                    self.mirror_retry.succeeded();
                    self.mirror_refresh.succeeded(std::time::Instant::now());
                }
                // The chip says the computer is away; the host asks again on its own clock rather
                // than every frame or never (SL-J11.8).
                Err(_) => self.mirror_retry.failed(std::time::Instant::now()),
            }
            if let Some(wait) = self.mirror_retry.wait_from(std::time::Instant::now()) {
                ctx.request_repaint_after(wait);
            }
            ctx.request_repaint();
        }
        self.poll_copy(ctx);
        self.poll_share(ctx);
        self.poll_mirror_clock(ctx);
        // A transport failure is the chip's own answer — the computer is away — and the mirror
        // the phone reads stays exactly as it was.
        if let Some(outcome) = self.link.take_outcome() {
            // The run's answer is the badge's only authority (SL-J11.6): a file the desktop held
            // or verified is marked here, and switching to the computer's own library hides it.
            self.ui.remember_on_server(outcome.on_server.iter().copied());
            let removal = send::remove_from_phone(self.sources.engine_mut(), &outcome, sortlens_cull::trash::Mode::Trash);
            let mut text = send::sentence(&outcome);
            text.push_str(&removal.coda);
            self.link.set_last(text);
            if let Some(notice) = removal.notice {
                self.ui.notice(notice);
            }
            ctx.request_repaint();
        }
        // The desktop page lands on the frame after it was asked for; the screen reads its rows
        // from the surface below. A refusal is kept on the link and said on the screen.
        while self.link.poll_page().is_some() {
            ctx.request_repaint();
        }
        // Thumbnails arrive already decoded from the four-worker pipeline (SL-J12 S3). The UI
        // thread only uploads textures and marks refused cells so they stop asking.
        while let Some((id, thumb)) = self.link.poll_thumbnail() {
            self.land_wire_thumbnail(ctx, id, &thumb);
            ctx.request_repaint();
        }
        while let Some(id) = self.link.poll_thumbnail_refusal() {
            if let Some((key, _)) = self.mirror_grid.remove(&id) {
                self.mirror_thumbs.remote_refused(key);
            }
            ctx.request_repaint();
        }
        // Viewer tiers (`Preview` 1024 / `Full` 2048, plus idle neighbour prefetch), explicit
        // "View original" progress/outcomes, and the legacy M8 remote shelf preview read.
        self.poll_viewer_tiers(ctx);
        // A remote rating or flag is the desktop's to confirm: the row the viewer shows only
        // moves here, from the answer the paired token's scope allowed (M9's first rung).
        while let Some((id, wrote, outcome)) = self.link.poll_annotation() {
            let saved = match outcome {
                // A write the desktop could not be reached for is still the person's change: it
                // waits in the queue, and the bar says so instead of the row pretending it moved.
                send::AnnotationOutcome::Held => RemoteSaved::Held,
                send::AnnotationOutcome::Refused(reason) => RemoteSaved::Refused(reason),
                send::AnnotationOutcome::Stored => match wrote {
                    send::AnnotationWrite::Rated(stars) => RemoteSaved::Rated(stars),
                    send::AnnotationWrite::Flagged(flag) => RemoteSaved::Flagged(flag),
                    send::AnnotationWrite::Labelled(label) => RemoteSaved::Labelled(label),
                    send::AnnotationWrite::Keyword(tag, add) => RemoteSaved::Keyword(tag, add),
                },
                send::AnnotationOutcome::Started => continue,
            };
            self.ui.remote_saved(id.value(), &saved);
            ctx.request_repaint();
        }
        // A collection write the computer answered (SL-J11.5): a stored membership is read back
        // with the next sync, so the collection paints the rows the person just added rather than
        // a copy changed locally, and a refusal is the computer's own sentence.
        while let Some((added, _collection, outcome)) = self.link.poll_collection() {
            match outcome {
                send::AnnotationOutcome::Stored => {
                    self.ui.notice(i18n::tr("Added to collection"));
                    if !added.is_empty() {
                        self.sync_mirror();
                    }
                    ctx.request_repaint();
                }
                send::AnnotationOutcome::Refused(reason) => {
                    self.ui
                        .notice_problem(i18n::fmt("The collection was not changed: {reason}", &[("reason", &reason)]));
                    ctx.request_repaint();
                }
                // A membership the computer could not be reached for is held and asked again on
                // the next frame it answers (SL-J11.5); the bar says so instead of a notice.
                send::AnnotationOutcome::Held => {
                    self.ui.notice(i18n::tr("Held for the computer; it goes when it answers"));
                    ctx.request_repaint();
                }
                send::AnnotationOutcome::Started => {}
            }
        }

        self.poll_tag_answers(ctx);
        self.poll_staged_culls(ctx);
        self.poll_restored_culls(ctx);
        self.ui.send = self.link.surface();
        // The link the platform reports (SL-J11.6), read every frame so the send section's Wi-Fi
        // rule follows a phone that walks off its network rather than a launch's first answer.
        self.ui.send_network = network::kind().surface();
        if self.link.writing_annotation()
            || self.link.writing_collection()
            || self.link.writing_tags()
            || self.link.staging_cull()
            || self.link.restoring_cull()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if self.ui.send.sending {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if self.ui.send.discovering {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.ui.phone_shelf && (self.link.reading_page() || self.link.page().is_none()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if self.ui.phone_remote_photo.as_ref().is_some_and(|view| view.loading) || self.link.reading_preview() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if self.link.thumbnails_busy() || self.link.viewer_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        if self.link.reading_original() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

/// Run the application in whatever window the platform host provides.
///
/// # Errors
/// The windowing system could not start.
pub fn run(options: eframe::NativeOptions, data_dir: PathBuf) -> eframe::Result {
    // A fresh install's Documents folder is empty, and iOS hides an empty file-sharing folder from
    // Files. The guide is the folder's first item, so the route has a door before a photo arrives.
    #[cfg(target_os = "ios")]
    let _ = places::ensure_files_guide(&places::documents_dir());
    eframe::run_native("Sortlens", options, Box::new(move |cc| Ok(Box::new(App::new(cc, data_dir)))))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use egui::{Rect, SafeAreaInsets, epaint::MarginF32, pos2, vec2};
    use sortlens_engine::{Engine, Filter};
    use sortlens_testkit::Fixture;
    use sortlens_ui::i18n;

    use super::{
        PageNotice, content_rect, forget_previous_containers, layout_insets, library_retry, page_notice, phone_only_refusal, places,
        rescan_roots, safe_bands,
    };

    /// The shell's panels start below the Dynamic Island and stop above the home indicator: the
    /// window is the whole screen, but nothing readable may be painted in the bands iOS reserves.
    #[test]
    fn the_shell_is_laid_out_inside_the_phones_safe_area() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(390.0, 844.0));
        let insets = SafeAreaInsets(MarginF32 {
            top: 62.0,
            bottom: 34.0,
            left: 0.0,
            right: 0.0,
        });
        let content = content_rect(screen, insets);
        assert_eq!(content.min, pos2(0.0, 62.0));
        assert_eq!(content.max, pos2(390.0, 810.0));
        let [top, bottom] = safe_bands(screen, insets);
        assert_eq!(top.height(), 62.0);
        assert_eq!(bottom.height(), 34.0);
        assert_eq!(top.min.y, 0.0);
        assert_eq!(bottom.max.y, 844.0);
    }

    /// The keyboard is an overlay, not a resize: the shell has to stop above its top edge or the
    /// bar a thumb aims at is painted under the keys. The larger of the home indicator and the
    /// keyboard wins because the keyboard's height already includes the home indicator.
    #[test]
    fn the_keyboard_lifts_the_shell_above_its_top_edge() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(390.0, 844.0));
        let safe = SafeAreaInsets(MarginF32 {
            top: 62.0,
            bottom: 34.0,
            left: 0.0,
            right: 0.0,
        });
        let typing = layout_insets(safe, 336.0);
        assert_eq!(typing.0.bottom, 336.0);
        assert_eq!(content_rect(screen, typing).max.y, 508.0);
        assert_eq!(content_rect(screen, typing).min.y, 62.0, "the status bar stays reserved");
        assert_eq!(layout_insets(safe, 0.0).0.bottom, 34.0, "keyboard down keeps the home indicator");
        assert_eq!(layout_insets(safe, 12.0).0.bottom, 34.0, "a shorter keyboard cannot raise the bar");
        assert_eq!(layout_insets(safe, f32::NAN).0.bottom, 34.0, "a broken frame is keyboard down");
        assert_eq!(content_rect(screen, layout_insets(safe, 4000.0)).height(), 0.0);
    }

    /// SL-J11.8's reconnect, as the shell sees it: a refused read schedules another ask, and the
    /// chip and Settings say when it is due. Only a shell reading the computer on a paired link
    /// has an ask to schedule; a local library or a forgotten pairing wears no countdown.
    #[test]
    fn the_phone_tells_the_shell_when_it_asks_the_computer_again() {
        use std::time::Duration;

        let waiting = Some(Duration::from_secs(5));
        assert_eq!(
            library_retry(waiting, true, true, true),
            waiting,
            "a phone on the computer's library that a read refused says when it asks again"
        );
        assert_eq!(
            library_retry(waiting, false, true, true),
            None,
            "this phone's own library asks no computer, whatever the clock last said"
        );
        assert_eq!(
            library_retry(waiting, true, false, false),
            None,
            "a forgotten pairing has nothing to ask"
        );
        assert_eq!(
            library_retry(waiting, true, true, false),
            None,
            "and neither has a link with no token"
        );
        assert_eq!(
            library_retry(None, true, true, true),
            None,
            "an ask in flight, or one that landed, has no wait to paint"
        );

        // The shell's own words for a wait: the chip while the computer is away, and Settings under
        // the source rows, both inside the window the host would hand over.
        let ctx = egui::Context::default();
        let mut state = sortlens_ui::UiState::new(sortlens_ui::ThemeKind::Charcoal, 0.0);
        assert_eq!(state.library_retry, None, "a fresh shell paints no countdown");
        state.send.paired = true;
        state.send.link = sortlens_ui::shell::LinkState::Away;
        state.library_source = sortlens_ui::LibraryChoice::Server;
        state.library_active = sortlens_ui::LibraryChoice::Server;
        state.library_retry = library_retry(Some(Duration::from_secs(5)), true, true, true);
        state.settings_open = true;
        state.narrow = true;
        let dir = std::env::temp_dir().join(format!("sortlens-phone-retry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut engine = Engine::open(&dir).expect("open a library");
        let mut thumbs = sortlens_ui::Thumbnails::new(dir.join("cache"));
        sortlens_ui::icons::install(&ctx);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(402.0, 780.0))),
                ..egui::RawInput::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    sortlens_ui::show(ui, &mut state, &mut engine, &mut thumbs);
                });
            },
        );
        output.textures_delta.clear();
        fn painted(output: &egui::FullOutput, needle: &str) -> bool {
            fn walk(shape: &egui::Shape, needle: &str) -> bool {
                match shape {
                    egui::Shape::Text(text) => text.galley.job.text.contains(needle),
                    egui::Shape::Vec(shapes) => shapes.iter().any(|shape| walk(shape, needle)),
                    _ => false,
                }
            }
            output.shapes.iter().any(|clipped| walk(&clipped.shape, needle))
        }
        assert!(
            painted(&output, "trying again in 5 s"),
            "the shell paints the wait the host handed it"
        );
        // A local library clears the host's field on its own frame; a shell handed one anyway must
        // still not paint it, because the chip's own guard decides what the library is.
        state.library_source = sortlens_ui::LibraryChoice::Phone;
        state.library_active = sortlens_ui::LibraryChoice::Phone;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(402.0, 780.0))),
                ..egui::RawInput::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    sortlens_ui::show(ui, &mut state, &mut engine, &mut thumbs);
                });
            },
        );
        output.textures_delta.clear();
        assert!(!painted(&output, "trying again in 5 s"), "and nothing on a local library");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// SL-J11.3's switch: while the computer's library is open, this phone's own library actions
    /// are refused by the host, with a sentence that names where the work belongs, and every
    /// action that belongs to the wire or the shell itself passes through.
    #[test]
    fn a_phone_only_action_is_refused_while_the_computers_library_is_open() {
        use crate::prefs::ActiveSource;
        use sortlens_ui::Action;

        let phone_only = [
            Action::PickFolder,
            Action::Rescan("Photos".to_owned()),
            Action::RemoveRoot("Photos".to_owned()),
            Action::Backup,
            Action::BackupNow,
            Action::RestoreBackup,
            Action::RestoreBackupNow,
            Action::ReopenRollbackLibrary,
        ];
        for action in phone_only {
            assert!(
                phone_only_refusal(ActiveSource::Phone, &action).is_none(),
                "this phone's own library takes {action:?}"
            );
            assert!(
                phone_only_refusal(ActiveSource::Server, &action).is_some(),
                "the computer's library refuses {action:?}"
            );
        }
        // The two refusals name the two different doors.
        assert_eq!(
            phone_only_refusal(ActiveSource::Server, &Action::PickFolder),
            Some("Add photos on the computer; they arrive here on the next sync.")
        );
        assert_eq!(
            phone_only_refusal(ActiveSource::Server, &Action::BackupNow),
            Some("Its backups are made on the computer.")
        );
        // Sending is not this phone's library: the queue travels to the computer while its copy is open.
        assert!(phone_only_refusal(ActiveSource::Server, &Action::SetSendWifiOnly(true)).is_none());
        assert!(phone_only_refusal(ActiveSource::Server, &Action::Quit).is_none());
    }

    /// Rotation moves the notch to a side; a desktop reports zero insets and keeps its whole
    /// window, bands and all.
    #[test]
    fn rotation_moves_the_insets_and_a_desktop_keeps_its_window() {
        let landscape = Rect::from_min_size(pos2(0.0, 0.0), vec2(844.0, 390.0));
        let insets = SafeAreaInsets(MarginF32 {
            top: 0.0,
            bottom: 21.0,
            left: 62.0,
            right: 62.0,
        });
        let content = content_rect(landscape, insets);
        assert_eq!(content.min, pos2(62.0, 0.0));
        assert_eq!(content.max, pos2(782.0, 369.0));

        let desktop = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0));
        assert_eq!(content_rect(desktop, SafeAreaInsets::default()), desktop);
        assert!(
            safe_bands(desktop, SafeAreaInsets::default())
                .iter()
                .all(|band| band.height() == 0.0)
        );
    }

    /// A stale frame or a split-screen transition can report an inset larger than the window. The
    /// layout must go empty rather than inside out, which would paint backwards.
    #[test]
    fn an_inset_larger_than_the_window_never_inverts_the_content_rect() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 200.0));
        let insets = SafeAreaInsets(MarginF32 {
            top: 300.0,
            bottom: 300.0,
            left: 400.0,
            right: 0.0,
        });
        let content = content_rect(screen, insets);
        assert!(content.width() >= 0.0, "{content:?}");
        assert!(content.height() >= 0.0, "{content:?}");
        for band in safe_bands(screen, insets) {
            assert!(band.height() >= 0.0, "{band:?}");
        }
    }

    /// A page's sentence counts the derivatives it wrote, not the assets it attempted: an
    /// iCloud-only original is attempted and skipped, and calling it imported is a lie the notice
    /// can avoid. A later page whose assets were all unreadable is not the end of the library.
    #[test]
    fn a_page_reports_the_photos_it_wrote_not_the_ones_it_attempted() {
        assert_eq!(page_notice(118, 120, true), PageNotice::First { wrote: 118, total: 120 });
        assert_eq!(page_notice(19, 19, false), PageNotice::More { wrote: 19 });
        assert_eq!(page_notice(0, 120, true), PageNotice::Unreadable);
        assert_eq!(
            page_notice(0, 40, false),
            PageNotice::Unreadable,
            "a later page whose assets were all unreadable is not the end of the library"
        );
        assert_eq!(page_notice(0, 0, false), PageNotice::End);
    }

    /// A reload says how many previews went, and says nothing when the library still holds every
    /// photo the cache does: a count of zero is not news the person needs.
    #[test]
    fn a_reload_says_how_many_previews_went() {
        assert_eq!(crate::App::prune_clause(0), None, "nothing removed is nothing to add");
        let one = crate::App::prune_clause(1).expect("one removed preview is news");
        assert_eq!(one, "; removed 1 photo(s) your library no longer has");
        assert!(
            !one.contains("photo(s)") || one.contains("1 photo(s)"),
            "the count is in the sentence: {one}"
        );
        let many = crate::App::prune_clause(12).expect("a page of deleted photos is news");
        assert!(many.contains("12 photo(s)"), "the count is in the sentence: {many}");
    }

    /// One sentence per unanswered change: PhotoKit reports a single import as several changes, and
    /// the row already up covers them all, so a second report must not stack a second sentence.
    #[test]
    fn a_pending_reload_absorbs_the_changes_it_already_answers() {
        assert_eq!(
            crate::App::library_change_notice(false),
            Some(i18n::tr("Your photo library changed while Sortlens was open.")),
            "the first change of a settled app is news"
        );
        assert_eq!(
            crate::App::library_change_notice(true),
            None,
            "a second report of the same import must not stack another sentence on the row already up"
        );
    }

    /// Every route the phone host's own words take, read out of the files themselves: `i18n::tr(`
    /// literals and `i18n::fmt(` templates in `lib.rs`, `prefs.rs` and `send.rs`. The shell's
    /// catalogue audit in `crates/ui` cannot read this crate, so the phone carries its own listing —
    /// a key routed here with no row is a notice that quietly stays English, which is the debt
    /// SL-L07 exists to pay.
    fn routed_keys() -> Vec<String> {
        let mut keys = Vec::new();
        // A route's literal may sit on the next line, so the whitespace after the parenthesis is
        // skipped before the opening quote is required.
        // Split here rather than on a literal marker, so these two lines do not list themselves.
        let markers = [["i18n", "::tr("].concat(), ["i18n", "::fmt("].concat()];
        for source in [
            include_str!("lib.rs"),
            include_str!("prefs.rs"),
            include_str!("send.rs"),
            include_str!("share.rs"),
        ] {
            for marker in &markers {
                for part in source.split(marker.as_str()).skip(1) {
                    if let Some(rest) = part.trim_start().strip_prefix('"')
                        && let Some(end) = rest.find('"')
                    {
                        keys.push(rest[..end].to_owned());
                    }
                }
            }
        }
        keys
    }

    /// The phone's routes are listed here and every one has a row in all six catalogues.
    #[test]
    fn the_hosts_words_have_a_row_in_every_catalogue() {
        let keys = routed_keys();
        for key in [
            "Settings could not be read in full; defaults are in use",
            "The library could not be opened: {error}",
            "The computer’s library could not be synced: {error}",
            "Synced {n} photo(s) from the computer",
            "No photo folders on this device are readable yet",
            "Indexing {folder}…",
            "Rescanning {folder}…",
            "Removed {n} photos from {folder}",
            "Nothing to suggest: the library is empty",
            "Looking at {n} photo(s)…",
            "Tagged “{tag}”",
            "Already tagged “{tag}”",
            "Put {n} photo(s) back",
            "Pairing with the desktop…",
            "Testing {host}:{port}…",
            "The desktop is forgotten; pairing again needs a fresh code",
            "Nothing to send: the chosen photos have no readable files",
            "Sending {n} photo(s) to the desktop…",
            "Stopping the send…",
            "That is not available on the phone yet",
            "Sharing is not available on this phone",
            "Nothing to share: the chosen photos have no readable files",
            "Shared {n} photo(s)",
            "Shared {n} photo(s); {missing} had no readable file",
            "Photo access is off. Turn on Photos in Settings to use your library.",
            "Photo access is limited to the photos you chose; change it in Settings.",
            "Reading your most recent photos…",
            "Reading more photos from your library…",
            "Imported {n} of {total} photo(s) from your library",
            "Imported {n} more photo(s) from your library",
            "No more photos in your library",
            "No photos were readable from your library",
            "Stopping the import…",
            "Import cancelled: {n} photo(s) were read from your library",
            "Your photo library changed while Sortlens was open.",
            "{n} photo(s) have something to suggest",
            "Paired with the desktop as {device}",
            "Pairing failed: {reason}",
            "That fingerprint is not a SHA-256 digest: {reason}",
            "Nothing was sent",
            "Sent {n} photo(s): {kept} kept, {removed} to remove",
            "; {n} failed: {reason}",
            "; {error}",
            " (stopped)",
            "; removed {n} from this phone",
            "; none of the {n} were removed from this phone",
            "; removed {removed} of {chosen} from this phone",
            " ({n} could not be removed: {reason})",
            "Could not remove {n} photo(s): {reason}",
            "Removed {n} photo(s) from this phone",
            "; none of the {n} were removed from this phone: {error}",
            "Could not remove {n} photo(s): {error}",
            "The desktop at {host}:{port} answered",
            "No answer from {host}:{port}: {reason}",
            "the pairing thread could not start: {error}",
            "the test thread could not start: {error}",
            "Backed up {files} file(s) to {folder}",
            "Restored {files} file(s) into {folder} — that folder is the open library now; {previous} is kept as the rollback folder",
            "No backup file is in the phone's backup folder.",
            "Added to collection",
            "The collection was not changed: {reason}",
            "No photographs are selected",
            "Held for the computer; it goes when it answers",
        ] {
            assert!(keys.iter().any(|seen| seen == key), "the listing lost {key:?}");
        }
        assert!(
            keys.len() >= 38,
            "only {} routes found; the audit is not reading the sources",
            keys.len()
        );
        for code in ["ar", "ja", "ko", "th", "vi", "zh-TW"] {
            let lang = i18n::from_code(code).expect("an offered interface language");
            for key in &keys {
                // Presence, not difference: a row that is a separator and a placeholder — the
                // `; {error}` the run's sentence appends — may legitimately read the same in a
                // language, and the row is what says the translator has seen it.
                assert!(
                    i18n::I18N.get(lang, "", key).is_some(),
                    "{code} has no row for the phone host's {key:?}"
                );
            }
        }
    }

    /// The phone's pairing and send notices read the interface language, and a count keeps the
    /// reader's own digits: the same rows the desktop's host paints, reached from a crate its
    /// catalogue audit cannot read.
    #[test]
    fn the_hosts_notices_read_the_interface_language() {
        let english = i18n::from_code("en").expect("English");
        let arabic = i18n::from_code("ar").expect("Arabic");
        i18n::set_current(english);
        assert_eq!(
            i18n::fmt("Pairing failed: {reason}", &[("reason", "denied")]),
            "Pairing failed: denied"
        );
        assert_eq!(
            i18n::tr("That is not available on the phone yet"),
            "That is not available on the phone yet"
        );
        i18n::set_current(arabic);
        let sent = i18n::fmt("Sending {n} photo(s) to the desktop…", &[("n", &i18n::count(3))]);
        assert!(sent.contains('٣'), "the count is in Arabic-Indic digits: {sent}");
        assert!(sent.contains("سطح المكتب"), "the noun is Arabic: {sent}");
        assert!(!sent.contains("photo"), "no English noun is left: {sent}");
        assert_ne!(i18n::tr("Stopping the send…"), "Stopping the send…");
        i18n::set_current(english);
    }

    /// A reinstall can move the app's whole data container. The catalog moves with it, but its
    /// roots are absolute paths into the container that is gone: left alone, the live library is
    /// indexed again beside them and the grid counts every photo twice. The host drops only the
    /// provably stale roots, and the live folder is scanned once.
    #[test]
    fn a_reinstall_that_moved_the_container_leaves_one_root_and_no_duplicate_photos() {
        let fixture = Fixture::new("phone-moved-container");
        let old_home = fixture.root().join("Containers/Data/Application/OLD");
        let new_home = fixture.root().join("Containers/Data/Application/NEW");
        let old_documents = old_home.join("Documents");
        fixture.jpeg("Containers/Data/Application/OLD/Documents/trip.jpg", [24, 84, 148], 48, 48);
        let mut engine = Engine::open(fixture.root().join("library")).expect("library opens");
        scan(&mut engine, &old_documents);
        assert_eq!(engine.count(&Filter::default()), 1);
        assert_eq!(engine.roots().len(), 1);

        // The install moved the container: the same files now live under NEW, while the root saved
        // in the catalog still names OLD.
        std::fs::rename(&old_home, &new_home).expect("the container moves");
        let data_dir = new_home.join("Library/Application Support/Sortlens");
        assert_eq!(
            places::roots_in_previous_containers(engine.roots(), &data_dir).len(),
            1,
            "the saved root is under a container that is gone"
        );
        assert_eq!(forget_previous_containers(&mut engine, &data_dir), 1);
        assert!(engine.roots().is_empty(), "the dead root left the catalog");

        scan(&mut engine, &new_home.join("Documents"));
        assert_eq!(engine.roots().len(), 1, "only the live container's root remains");
        assert_eq!(engine.count(&Filter::default()), 1, "the photo is not counted twice");
    }

    /// A pull on a files-only phone rescans the folders the person put in the app: the reload path
    /// is not gated behind Photos, which has nothing to read there, and asks the folder watch
    /// instead of returning early the way it does when the library has no answer.
    #[test]
    fn a_reload_without_photo_access_still_scans_the_apps_own_folders() {
        let unique = format!("sortlens-reload-folders-{}-{}", std::process::id(), line!());
        let root = std::env::temp_dir().join(unique).join("Documents");
        std::fs::create_dir_all(&root).expect("a disposable folder");
        let store = root.parent().expect("the temporary root").join("own-folders.tsv");
        let roots = vec![root.clone()];
        let mut watch = places::FolderWatch::open(roots.clone(), store);
        watch.remember(&roots);

        // The folder as the last scan left it: nothing to read, so the pull is not silent.
        assert!(
            rescan_roots(&mut watch, roots.clone()).is_empty(),
            "an untouched folder is not scanned"
        );
        std::fs::write(root.join("IMG_0001.jpg"), b"fixture").expect("a disposable photo");
        assert_eq!(
            rescan_roots(&mut watch, roots.clone()),
            roots,
            "the copy the person made is the folder a pull scans"
        );
        assert!(rescan_roots(&mut watch, roots.clone()).is_empty(), "and one pull is one scan of it");
        let _ = std::fs::remove_dir_all(root.parent().expect("the temporary root"));
    }

    #[test]
    fn scroll_direction_follows_painted_cell_movement_regardless_of_sort_order() {
        use super::{detect_scroll_direction, send::ScrollDirection};
        use sortlens_core::PhotoId;

        let prev = [PhotoId(90), PhotoId(50), PhotoId(12), PhotoId(7)];
        let down = [PhotoId(50), PhotoId(12), PhotoId(7), PhotoId(3)];
        let up = [PhotoId(120), PhotoId(90), PhotoId(50), PhotoId(12)];
        assert_eq!(
            detect_scroll_direction(&prev, &down, ScrollDirection::Backward),
            ScrollDirection::Forward
        );
        assert_eq!(
            detect_scroll_direction(&prev, &up, ScrollDirection::Forward),
            ScrollDirection::Backward
        );
        assert_eq!(
            detect_scroll_direction(&prev, &[PhotoId(999)], ScrollDirection::Backward),
            ScrollDirection::Backward,
            "disjoint jump preserves the last known direction"
        );
    }

    /// Scan `folder` through the engine's own command and wait for the worker, the way the host's
    /// scan queue does.
    fn scan(engine: &mut Engine, folder: &std::path::Path) {
        engine
            .run("library.addFolder", &serde_json::json!({ "path": folder.to_string_lossy() }))
            .expect("scan starts");
        loop {
            if engine.poll().is_some() {
                continue;
            }
            if engine.scan_progress().is_some() {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            }
            break;
        }
    }
}
