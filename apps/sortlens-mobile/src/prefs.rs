//! What the phone remembers between launches.
//!
//! A phone has no configuration folder to inherit: the app's private data directory is the only
//! place it may write, and the OS ends the process whenever it feels like it. So the choices its
//! shell actually offers — the theme, how dense the grid is, its layout, whether motion plays, and
//! the order the library opens in — are kept in the suite's own `craft-settings` document,
//! `config.toml`, beside the catalog. The ids are the desktop's ids, so the same file means the
//! same thing on either.
//!
//! The document holds only what the phone can change today. A file written by the desktop carries
//! keys this build does not read; `craft-settings` keeps them, so choosing a theme on the phone
//! never drops a desktop setting it did not understand.

use std::path::{Path, PathBuf};

use craft_settings::{LoadReport, Settings, SettingsStore};
use serde::{Deserialize, Serialize};
use sortlens_engine::Sort;
use sortlens_ui::{Action, Density, GridMode, LibraryMode, LibraryOpen, Motion, ThemeKind, UiState, i18n};

use crate::appearance;

/// The whole settings document: the desktop's two sections, cut down to the phone's own choices.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhonePrefs {
    /// Look and feel.
    pub appearance: Appearance,
    /// The library grid.
    pub library: Library,
    /// The link to a paired desktop, if there is one.
    pub desktop: DesktopPrefs,
    /// Which libraries the shell may read, and which one it reads now (SL-J11).
    pub sources: Sources,
    /// A random, non-secret id for this app installation. The phone sends it when it pairs, so
    /// pairing again revokes the token this installation held before. Empty in a file from an
    /// older build and filled on the next launch; it names an installation, never a person.
    #[serde(default)]
    pub install: String,
    /// What the search screen remembers between launches.
    pub search: Search,
}

/// Look and feel: the same four ids the desktop stores. The theme's default is the phone's own
/// one: `system` follows the light/dark setting iOS reports, and a preset is a choice that outranks
/// it. The other three keep the desktop's defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// Theme id: `charcoal`, `midnight`, `silver`, `paper`, `high-contrast`, or `system` to follow
    /// the phone's own light/dark setting.
    pub theme: String,
    /// Grid density id: `compact`, `comfortable` or `roomy`.
    pub density: String,
    /// Grid layout id: `square` or `justified`.
    pub grid: String,
    /// Motion id: `full` or `reduced`.
    pub motion: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: appearance::FOLLOW_PHONE.into(),
            density: "comfortable".into(),
            grid: "justified".into(),
            motion: "full".into(),
        }
    }
}

/// The library choices the phone's own header and gestures offer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    /// The order the grid opens in: every id [`Sort`] names, including the desktop's spellings.
    pub sort: String,
    /// How many cells across the phone's grid paints, once a pinch has chosen: one of the
    /// handoff's `GRID_COLUMN_STEPS` (6/5/4/3/2). `None` is the width's own answer, which is what
    /// a phone that has never been pinched shows; the reference keeps the same pair under
    /// `sortlens_library_grid_view`.
    pub columns: Option<u8>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            sort: Sort::Natural.id().into(),
            columns: None,
        }
    }
}

/// Which libraries this phone is set up to read (SL-J11): its own, the paired desktop's, or both
/// configured with one of them active at a time.
///
/// A mode is a *choice*, not a connection: `Both` says both were set up, never that the desktop is
/// reachable or that its catalog has been mirrored, and the shell asks
/// [`PhonePrefs::active_source`] which one it reads. The ids are file format, not a person's words
/// for the two libraries, so no catalogue row carries them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySource {
    /// This phone's own catalog only.
    Phone,
    /// The paired desktop's catalog only.
    Server,
    /// Both configured; one of them active.
    Both,
}

impl LibrarySource {
    /// Every mode the onboarding question offers, in the order it asks them.
    pub const ALL: [Self; 3] = [Self::Phone, Self::Server, Self::Both];

    /// The id the settings document stores.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::Server => "server",
            Self::Both => "both",
        }
    }

    /// The mode an id names; `None` for an id this build does not know, which reads as a default.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.id() == id)
    }

    /// Whether a shell in this mode may read this phone's own catalog.
    #[must_use]
    pub const fn reads_phone(self) -> bool {
        !matches!(self, Self::Server)
    }

    /// Whether a shell in this mode may read the desktop's catalog.
    #[must_use]
    pub const fn reads_server(self) -> bool {
        !matches!(self, Self::Phone)
    }

    /// The shell's copy of the mode, so the Library source page can tick the chosen row.
    #[must_use]
    pub const fn mode(self) -> LibraryMode {
        match self {
            Self::Phone => LibraryMode::Phone,
            Self::Server => LibraryMode::Server,
            Self::Both => LibraryMode::Both,
        }
    }
}

/// Which configured library the shell is reading right now (SL-J11).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ActiveSource {
    /// This phone's own catalog.
    #[default]
    Phone,
    /// The paired desktop's catalog, mirrored into a folder of its own.
    Server,
}

impl ActiveSource {
    /// The two sources a shell can read, this phone's first.
    pub const ALL: [Self; 2] = [Self::Phone, Self::Server];

    /// The id the settings document stores.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::Server => "server",
        }
    }

    /// The source an id names; `None` for an id this build does not know.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.id() == id)
    }

    /// The shell's copy of the open library, so a page can name which one it is reading.
    #[must_use]
    pub const fn open(self) -> LibraryOpen {
        match self {
            Self::Phone => LibraryOpen::Phone,
            Self::Server => LibraryOpen::Server,
        }
    }
}

/// The searches the phone has run, newest first: the list the Recents page paints.
///
/// The reference app keeps this in AsyncStorage (`recentSearches.ts`); a phone has no such store
/// here, so the same list lives in the settings document beside the theme and the grid density.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Search {
    /// The queries, newest first; the shell trims and caps them at its own twelve.
    pub recents: Vec<String>,
}

/// The phone's link to a paired desktop (SL-J04/J05 from the app): where it is, and the token a
/// successful pairing left behind.
///
/// The code is never stored — it is a human carrier, not a credential — and an empty token means
/// unpaired, so a file from before a pairing opens unpaired and stays honest.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopPrefs {
    /// The desktop's address, as the person typed it (its `listening` line's host).
    pub host: String,
    /// The port the desktop's server announced.
    pub port: u16,
    /// Where a pairing used to leave its bearer token. `secret::adopt` moves it into the platform
    /// vault on the first frame and clears this, so a file from before that change still pairs and
    /// a new file keeps only the address and the device name.
    pub token: String,
    /// The device name the server recorded for this phone.
    pub device: String,
    /// Where a pinned TLS fingerprint used to be written by hand. secret::adopt_pin moves it
    /// into the platform vault on the first frame and clears this, so a file from before that
    /// change still pins the desktop and a new file keeps the fingerprint nowhere on disk.
    #[serde(default)]
    pub tls: String,
}

impl DesktopPrefs {
    /// Whether this phone was ever paired with a desktop.
    ///
    /// The token is a credential and lives in the vault, not here, so the address, its port and the
    /// device name the server recorded are what the file can still answer with — after a pairing it
    /// holds all three, and `forget` clears all three.
    #[must_use]
    pub fn paired(&self) -> bool {
        !self.host.is_empty() || self.port != 0 || !self.device.is_empty()
    }
}

/// The library-source choice (SL-J11), kept as the ids [`LibrarySource`] and [`ActiveSource`] name.
///
/// The ids are read through those types rather than trusted as booleans, so a file written by a
/// later build is an unknown id that reads as a default, not a damaged file. Empty means the file
/// predates the choice: [`PhonePrefs::library_source`] infers it from the pairing the file records
/// and [`migrate_sources`] writes that answer down once.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sources {
    /// The whole choice: `phone`, `server` or `both`.
    pub library: String,
    /// Which of the configured libraries the shell reads: `phone` or `server`.
    pub active: String,
}

impl Settings for PhonePrefs {
    const APP_ID: &'static str = "sortlens";
    const SCHEMA_VERSION: u32 = 1;
}

/// The file: `config.toml` in the app's own directory, beside the library and never inside it.
#[must_use]
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(craft_settings::store::CONFIG_FILE)
}

/// Open the phone's settings. Never fails: a damaged file is moved aside and the report says so.
#[must_use]
pub fn open(data_dir: &Path) -> (SettingsStore<PhonePrefs>, LoadReport) {
    SettingsStore::<PhonePrefs>::open_at(data_dir)
}

/// What to tell the person when the file could not be read in full.
#[must_use]
pub fn notice(report: &LoadReport) -> Option<&'static str> {
    report
        .has_problems()
        .then_some(i18n::tr("Settings could not be read in full; defaults are in use"))
}

impl PhonePrefs {
    /// The theme the file names under the phone's appearance `style`; an unknown id reads as the
    /// default. `system` asks the module which preset this phone's light or dark setting wants.
    #[must_use]
    pub fn theme(&self, style: appearance::Style) -> ThemeKind {
        appearance::resolve(&self.appearance.theme, style)
    }

    /// Whether this file asks the phone to follow its own light/dark setting rather than a preset.
    #[must_use]
    pub fn follows_system(&self) -> bool {
        self.appearance.theme == appearance::FOLLOW_PHONE
    }

    /// The libraries this phone is set up to read: the choice the file holds, or — in a file that
    /// predates it — what the pairing it records means. A paired phone has both configured; an
    /// unpaired one has only its own library.
    ///
    /// A stored choice that reads the desktop is honoured only while the file still records that
    /// desktop: Settings' Remove and Clear local data forget the pairing, and a choice is not a
    /// connection — the shell reads the catalog that is here rather than naming one that is gone.
    #[must_use]
    pub fn library_source(&self) -> LibrarySource {
        let stored = LibrarySource::parse(&self.sources.library).unwrap_or_else(|| {
            if self.desktop.paired() {
                LibrarySource::Both
            } else {
                LibrarySource::Phone
            }
        });
        if stored.reads_server() && !self.desktop.paired() {
            return LibrarySource::Phone;
        }
        stored
    }

    /// Which configured library the shell reads now: the stored active source when the mode offers
    /// it, otherwise the mode's own answer — a server-only setup reads the desktop whatever the
    /// active id says, and `Both` opens on this phone's library until the person asks otherwise.
    #[must_use]
    pub fn active_source(&self) -> ActiveSource {
        match self.library_source() {
            LibrarySource::Phone => ActiveSource::Phone,
            LibrarySource::Server => ActiveSource::Server,
            LibrarySource::Both => ActiveSource::parse(&self.sources.active).unwrap_or_default(),
        }
    }

    /// Apply the saved choices to a fresh shell. Every id is parsed the way the desktop parses it,
    /// so an unknown one falls back to its default rather than refusing to open.
    pub fn apply(&self, ui: &mut UiState) {
        ui.theme_follows_system = self.follows_system();
        ui.density = Density::from_id(&self.appearance.density);
        ui.grid_mode = GridMode::from_id(&self.appearance.grid);
        ui.motion = Motion::from_id(&self.appearance.motion);
        let sort = Sort::parse(&self.library.sort);
        ui.sort = sort;
        ui.library_sort = sort;
        ui.recent_searches = self.search.recents.clone();
        // Which libraries are set up, and which one this launch reads (SL-J11): the page paints the
        // choice from the file, and the host opens the catalog the second answer names.
        ui.library_mode = self.library_source().mode();
        ui.library_open = self.active_source().open();
        // A count another build wrote is not a step this one can paint, so it falls back to the
        // width's own answer rather than to a grid the pinch could not leave.
        ui.phone_columns = self
            .library
            .columns
            .and_then(|columns| sortlens_ui::phone_grid_step(usize::from(columns)));
    }
}

/// Write down the library-source choice a file that predates it implies (SL-J11).
///
/// A file from before the choice existed has no `[sources]` ids; what it means is the pairing it
/// records — a phone paired with a desktop has both libraries configured, an unpaired one has only
/// its own. The answer is written once, so a switch to the desktop made later is the person's and
/// is not inferred away on the next launch. The pairing itself is never touched.
///
/// Returns whether the document gained the choice. A refused write leaves the in-memory answer in
/// place, which is what this launch reads, and the next launch infers the same thing again.
pub(crate) fn migrate_sources(store: &mut SettingsStore<PhonePrefs>) -> bool {
    if LibrarySource::parse(&store.get().sources.library).is_some() {
        return false;
    }
    let library = store.get().library_source();
    let active = store.get().active_source();
    store.update(|prefs| {
        prefs.sources.library = library.id().to_owned();
        prefs.sources.active = active.id().to_owned();
    });
    store.flush().is_ok()
}

/// The installation id this phone pairs with, minted once and kept in the settings document.
///
/// It is not a credential: the bearer token stays in the platform vault. The id lets the server
/// recognise a re-pairing from the same installation and drop the token that installation used
/// before, so a reinstall does not leave an orphaned credential alive. A host whose random
/// source fails gets an empty id and keeps the older pairing behaviour rather than refusing to
/// open.
pub(crate) fn ensure_install(store: &mut SettingsStore<PhonePrefs>) -> String {
    let existing = store.get().install.clone();
    if !existing.is_empty() {
        return existing;
    }
    let Ok(entropy) = sortlens_remote::pairing::os_entropy() else {
        return String::new();
    };
    let install = sortlens_remote::pairing::generate_install_id(&entropy);
    store.update(|prefs| prefs.install = install.clone());
    // A pairing that sends an id the document did not keep would revoke nothing on the next
    // launch; an unwritable document keeps the older, id-less behaviour instead.
    if store.flush().is_err() {
        return String::new();
    }
    install
}

/// Keep the phone's recent searches in the settings file, the way [`PhonePrefs::apply`] reads
/// them back.
///
/// The shell owns the list and the file is the only place a phone may keep it; the reference app
/// used AsyncStorage. Returns true when the document changed, so a frame that changed nothing
/// costs one comparison and no write.
pub(crate) fn remember_searches(store: &mut SettingsStore<PhonePrefs>, recents: &[String]) -> bool {
    if store.get().search.recents == recents {
        return false;
    }
    store.update(|prefs| prefs.search.recents = recents.to_vec());
    true
}

/// Keep the grid's pinched column count in the settings file, the way [`PhonePrefs::apply`]
/// reads it back.
///
/// A pinch is a gesture, not an action, so the shell owns the count and the frame that changed it
/// writes it — the same rule the search recents follow. Returns true when the document changed.
pub(crate) fn remember_columns(store: &mut SettingsStore<PhonePrefs>, columns: Option<usize>) -> bool {
    let stored = columns.and_then(|columns| u8::try_from(columns).ok());
    if store.get().library.columns == stored {
        return false;
    }
    store.update(|prefs| prefs.library.columns = stored);
    true
}

/// Forget what this phone kept for itself: the searches, the grid's pinched count, the library
/// order, the density, layout and motion, and the paired desktop's address and device name.
///
/// The reference's `clearLocalAppData` wipes its own key list and keeps the appearance preference;
/// the theme is kept beside it here, because it describes the phone rather than the library. The
/// installation id is kept too: it is the name this installation pairs under, so dropping it would
/// make the next pairing revoke no token. The token and pinned digest live in the vault, not in
/// this document — the host clears them beside this, which is why the pairing is forgotten here.
pub(crate) fn clear_local_data(store: &mut SettingsStore<PhonePrefs>) {
    store.update(|prefs| {
        let theme = std::mem::take(&mut prefs.appearance.theme);
        prefs.appearance = Appearance {
            theme,
            ..Appearance::default()
        };
        // A bare `None` cannot overwrite a count already in the file: the document has no null,
        // so the settings writer leaves an absent key in place and the old pinch returns on the
        // next launch. Zero is not a step on the ladder, and `apply` reads it as `None` — the
        // width's own count, which is what clearing means.
        prefs.library = Library {
            columns: Some(0),
            ..Library::default()
        };
        prefs.desktop = DesktopPrefs::default();
        // The choice named that desktop, so it goes with it: an empty `[sources]` reads as "no
        // choice yet", which the next launch answers with this phone's own library.
        prefs.sources = Sources::default();
        prefs.search = Search::default();
    });
}

/// Write a choice into the document: the one place an action becomes a stored id.
///
/// Returns true when the action was a setting at all. Kept out of [`App`](crate::App) so the
/// mapping is tested without a window: the round-trip test drives these same actions and reads the
/// file back.
pub(crate) fn record(store: &mut SettingsStore<PhonePrefs>, action: &Action) -> bool {
    match action {
        Action::FollowSystemAppearance => {
            store.update(|prefs| prefs.appearance.theme = appearance::FOLLOW_PHONE.to_owned());
        }
        Action::SetTheme(kind) => {
            store.update(|prefs| prefs.appearance.theme = kind.id().to_owned());
        }
        Action::SetDensity(density) => {
            store.update(|prefs| prefs.appearance.density = density.id().to_owned());
        }
        Action::SetGrid(mode) => {
            store.update(|prefs| prefs.appearance.grid = mode.id().to_owned());
        }
        Action::SetMotion(motion) => {
            store.update(|prefs| prefs.appearance.motion = motion.id().to_owned());
        }
        Action::SetSort(sort) => {
            store.update(|prefs| prefs.library.sort = sort.id().to_owned());
        }
        Action::ChooseLibraryMode(mode) => {
            let source = match mode {
                LibraryMode::Phone => LibrarySource::Phone,
                LibraryMode::Server => LibrarySource::Server,
                LibraryMode::Both => LibrarySource::Both,
            };
            store.update(|prefs| {
                prefs.sources.library = source.id().to_owned();
                // A mode that names one library also opens it; `Both` keeps whichever of the two was
                // last read, which is the whole point of having both configured.
                if let Some(active) = match source {
                    LibrarySource::Phone => Some(ActiveSource::Phone),
                    LibrarySource::Server => Some(ActiveSource::Server),
                    LibrarySource::Both => None,
                } {
                    prefs.sources.active = active.id().to_owned();
                }
            });
        }
        Action::OpenLibrary(library) => {
            let active = match library {
                LibraryOpen::Phone => ActiveSource::Phone,
                LibraryOpen::Server => ActiveSource::Server,
            };
            store.update(|prefs| prefs.sources.active = active.id().to_owned());
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use sortlens_testkit::Fixture;

    /// Write the whole document through the real file and read it back, the way a restart does.
    fn round_trip(fixture: &Fixture, prefs: &PhonePrefs) -> SettingsStore<PhonePrefs> {
        let (mut store, _) = open(fixture.root());
        store.set(prefs.clone());
        store.flush().expect("the settings file is writable");
        let (store, report) = open(fixture.root());
        assert!(!report.has_problems(), "a file this build wrote reads back cleanly");
        store
    }

    /// The shell as a launch would build it from the file.
    fn applied(store: &SettingsStore<PhonePrefs>) -> UiState {
        let mut ui = UiState::new(store.get().theme(appearance::Style::Unspecified), 0.0);
        store.get().apply(&mut ui);
        ui
    }

    #[test]
    fn a_fresh_phone_follows_its_own_appearance_and_keeps_the_desktops_other_choices() {
        let prefs = PhonePrefs::default();
        assert_eq!(prefs.appearance.theme, appearance::FOLLOW_PHONE);
        assert!(prefs.follows_system(), "a fresh phone follows the OS, not a preset");
        assert_eq!(prefs.appearance.density, Density::default().id());
        assert_eq!(prefs.appearance.grid, GridMode::default().id());
        assert_eq!(prefs.appearance.motion, Motion::default().id());
        assert_eq!(prefs.library.sort, Sort::Natural.id());
        // And the defaults really are what an empty shell opens with: a phone with no file follows
        // its own appearance and the shell knows it does, so Settings ticks the right row.
        let mut ui = UiState::new(prefs.theme(appearance::Style::Dark), 0.0);
        prefs.apply(&mut ui);
        assert!(ui.theme_follows_system);
        assert_eq!(ui.theme, ThemeKind::Charcoal, "a default phone at night is the neutral dark preset");
        assert_eq!(ui.density, Density::default());
        assert_eq!(ui.grid_mode, GridMode::default());
        assert_eq!(ui.motion, Motion::default());
        assert_eq!(ui.sort, Sort::Natural);
    }

    /// A pinched column count is a step of the handoff's ladder and survives a restart; a count
    /// this build cannot paint falls back to the width's own answer.
    #[test]
    fn a_pinched_grid_remembers_its_columns() {
        let fixture = Fixture::new("phone-settings-columns");
        let prefs = PhonePrefs {
            library: Library {
                columns: Some(5),
                ..Library::default()
            },
            ..PhonePrefs::default()
        };
        assert_eq!(applied(&round_trip(&fixture, &prefs)).phone_columns, Some(5));

        // The frame that commits a pinch writes the count; a frame that changes nothing writes
        // nothing.
        let (mut store, _) = open(fixture.root());
        assert!(!remember_columns(&mut store, Some(5)), "the same count is no write");
        assert!(remember_columns(&mut store, Some(2)), "a new step is");
        store.flush().expect("the settings file is writable");
        let (store, _) = open(fixture.root());
        assert_eq!(applied(&store).phone_columns, Some(2), "the pinch survives a restart");

        // A file written by another build with a count this one has no step for is not a grid the
        // pinch could leave, so the phone opens at its width's own answer.
        let odd = PhonePrefs {
            library: Library {
                columns: Some(9),
                ..Library::default()
            },
            ..PhonePrefs::default()
        };
        assert_eq!(applied(&round_trip(&fixture, &odd)).phone_columns, None);
    }

    /// The saved `system` id is resolved against the phone's appearance on every launch, and a
    /// preset written by a tap is the person's own answer until the Settings row asks again.
    #[test]
    fn a_preset_ends_the_phone_following_and_the_row_brings_it_back() {
        let fixture = Fixture::new("phone-settings-system");
        let (mut store, _) = open(fixture.root());
        assert!(store.get().follows_system(), "a fresh phone follows the OS");
        assert_eq!(store.get().theme(appearance::Style::Light), ThemeKind::Paper);

        assert!(record(&mut store, &Action::SetTheme(ThemeKind::Silver)));
        assert!(!store.get().follows_system(), "a preset is an explicit choice");
        assert_eq!(
            store.get().theme(appearance::Style::Dark),
            ThemeKind::Silver,
            "and the OS must not override it"
        );

        assert!(record(&mut store, &Action::FollowSystemAppearance));
        assert!(store.get().follows_system());
        assert_eq!(store.get().theme(appearance::Style::Dark), ThemeKind::Charcoal);
        store.flush().expect("the settings file is writable");

        let (store, report) = open(fixture.root());
        assert!(!report.has_problems());
        assert!(store.get().follows_system(), "the row's answer survives a restart");
    }

    /// Every id the shell can offer comes back as itself. A document that stored a theme and read a
    /// default would fail here, one variant at a time.
    #[test]
    fn every_id_the_shell_offers_survives_a_restart() {
        let fixture = Fixture::new("phone-settings-ids");
        for theme in ThemeKind::ALL {
            let prefs = PhonePrefs {
                appearance: Appearance {
                    theme: theme.id().to_owned(),
                    ..Appearance::default()
                },
                ..PhonePrefs::default()
            };
            assert_eq!(
                round_trip(&fixture, &prefs).get().theme(appearance::Style::Unspecified),
                theme,
                "theme {}",
                theme.id()
            );
        }
        for density in Density::ALL {
            let prefs = PhonePrefs {
                appearance: Appearance {
                    density: density.id().to_owned(),
                    ..Appearance::default()
                },
                ..PhonePrefs::default()
            };
            let ui = applied(&round_trip(&fixture, &prefs));
            assert_eq!(ui.density, density, "density {}", density.id());
        }
        for mode in GridMode::ALL {
            let prefs = PhonePrefs {
                appearance: Appearance {
                    grid: mode.id().to_owned(),
                    ..Appearance::default()
                },
                ..PhonePrefs::default()
            };
            let ui = applied(&round_trip(&fixture, &prefs));
            assert_eq!(ui.grid_mode, mode, "grid {}", mode.id());
        }
        for motion in Motion::ALL {
            let prefs = PhonePrefs {
                appearance: Appearance {
                    motion: motion.id().to_owned(),
                    ..Appearance::default()
                },
                ..PhonePrefs::default()
            };
            let ui = applied(&round_trip(&fixture, &prefs));
            assert_eq!(ui.motion, motion, "motion {}", motion.id());
        }
        for sort in Sort::ALL {
            let prefs = PhonePrefs {
                library: Library {
                    sort: sort.id().to_owned(),
                    ..Library::default()
                },
                ..PhonePrefs::default()
            };
            let ui = applied(&round_trip(&fixture, &prefs));
            assert_eq!(ui.sort, sort, "sort {}", sort.id());
            assert_eq!(ui.library_sort, sort, "the library's own order follows the file");
        }
    }

    /// A choice made with a tap reaches the file, and an action that is not a setting never writes.
    /// This drives the same helper [`App::apply`](crate::App) drives, so a missing arm fails here.
    #[test]
    fn a_choice_becomes_an_id_in_the_file_and_other_actions_do_not() {
        let fixture = Fixture::new("phone-settings-record");
        let (mut store, _) = open(fixture.root());
        assert!(record(&mut store, &Action::SetDensity(Density::Compact)));
        assert!(record(&mut store, &Action::SetGrid(GridMode::Square)));
        assert!(record(&mut store, &Action::SetMotion(Motion::Reduced)));
        assert!(record(&mut store, &Action::SetSort(Sort::Newest)));
        assert!(record(&mut store, &Action::SetTheme(ThemeKind::Paper)));
        assert!(!record(&mut store, &Action::Notice("hello".into())), "a notice is not a setting");
        assert!(!record(&mut store, &Action::PickFolder), "adding photos is not a setting");
        store.flush().expect("the settings file is writable");

        let (store, report) = open(fixture.root());
        assert!(!report.has_problems());
        assert_eq!(store.get().theme(appearance::Style::Unspecified), ThemeKind::Paper);
        assert!(!store.get().follows_system(), "a tapped preset stops the phone following the OS");
        let ui = applied(&store);
        assert_eq!(ui.density, Density::Compact);
        assert_eq!(ui.grid_mode, GridMode::Square);
        assert_eq!(ui.motion, Motion::Reduced);
        assert_eq!(ui.sort, Sort::Newest);
    }

    /// An id from a later build reads as its default, and the file is not treated as damaged.
    #[test]
    fn an_unknown_id_reads_as_its_default() {
        let fixture = Fixture::new("phone-settings-future");
        let text = "schema_version = 1\n\n[appearance]\ntheme = \"paper\"\ndensity = \"gigantic\"\ngrid = \"mosaic\"\n";
        std::fs::write(path(fixture.root()), text).expect("a writable fixture");

        let (store, report) = open(fixture.root());
        assert!(!report.has_problems(), "an unknown value is not a damaged file");
        assert_eq!(
            store.get().theme(appearance::Style::Unspecified),
            ThemeKind::Paper,
            "a known id still decides"
        );
        let ui = applied(&store);
        assert_eq!(ui.density, Density::default(), "an unknown density reads as the default");
        assert_eq!(ui.grid_mode, GridMode::default(), "an unknown layout reads as the default");
    }

    /// A file with keys this build has never heard of keeps them: saving a theme on the phone must
    /// not throw away a setting the desktop wrote.
    #[test]
    fn a_later_builds_keys_stay_in_the_file() {
        let fixture = Fixture::new("phone-settings-keys");
        let text = "schema_version = 1\n\n[appearance]\ntheme = \"charcoal\"\n\n[experimental]\nshiny = true\n";
        std::fs::write(path(fixture.root()), text).expect("a writable fixture");

        let (mut store, _) = open(fixture.root());
        store.update(|prefs| prefs.appearance.theme = ThemeKind::Silver.id().to_owned());
        store.flush().expect("the settings file is writable");
        let written = std::fs::read_to_string(path(fixture.root())).expect("the file this build wrote");
        assert!(written.contains("shiny"), "an unknown key stays in the file:\n{written}");
        assert!(written.contains("silver"), "and this build's change is there too:\n{written}");
    }

    /// A damaged file is moved aside, the defaults are used, and the person is told.
    #[test]
    fn a_damaged_file_is_moved_aside_and_says_so() {
        let fixture = Fixture::new("phone-settings-damaged");
        std::fs::write(path(fixture.root()), "this is not [[[ toml").expect("a writable fixture");

        let (store, report) = open(fixture.root());
        assert!(report.broken_moved_to.is_some(), "the damaged file is kept, not deleted");
        assert_eq!(*store.get(), PhonePrefs::default(), "defaults are in use");
        assert_eq!(notice(&report), Some("Settings could not be read in full; defaults are in use"));
        // A clean file says nothing at all.
        let clean = Fixture::new("phone-settings-clean");
        let (_, report) = open(clean.root());
        assert_eq!(notice(&report), None);
    }

    /// The document sits beside the library, never inside it: clearing the catalog cannot take the
    /// preferences with it.
    #[test]
    fn the_file_sits_beside_the_library_and_never_inside_it() {
        let fixture = Fixture::new("phone-settings-path");
        let file = path(fixture.root());
        assert_eq!(file, fixture.root().join("config.toml"));
        assert!(!file.starts_with(crate::places::library_dir(fixture.root())));
    }

    /// The Recents page's list survives a relaunch: a phone keeps it in this document beside the
    /// theme, the way the handoff kept it in AsyncStorage, and a frame that changed nothing writes
    /// nothing.
    #[test]
    fn the_recent_searches_survive_a_relaunch() {
        let fixture = Fixture::new("phone-settings-recents");
        let (mut store, _) = open(fixture.root());
        assert!(!remember_searches(&mut store, &[]), "a fresh phone has nothing to write");
        let recents = vec!["beach".to_owned(), "sunset".to_owned()];
        assert!(remember_searches(&mut store, &recents), "a new list is written");
        assert!(
            !remember_searches(&mut store, &recents),
            "the same list is not rewritten on every frame"
        );
        store.flush().expect("the settings file is writable");

        let (reopened, report) = open(fixture.root());
        assert!(!report.has_problems());
        assert_eq!(
            applied(&reopened).recent_searches,
            recents,
            "the search screen opens with what was run"
        );

        let (mut cleared, _) = open(fixture.root());
        assert!(remember_searches(&mut cleared, &[]), "Clear writes the empty list");
        cleared.flush().expect("the settings file is writable");
        let (reopened, _) = open(fixture.root());
        assert!(
            applied(&reopened).recent_searches.is_empty(),
            "and a relaunch opens on the empty page"
        );
    }

    /// The installation id is minted once, is on the documented alphabet, is kept in the
    /// settings document rather than the vault, and survives a relaunch so a re-pair matches.
    #[test]
    fn the_installation_id_is_minted_once_and_survives_a_relaunch() {
        let fixture = Fixture::new("phone-settings-install");
        let (mut store, _) = open(fixture.root());
        let first = ensure_install(&mut store);
        assert_eq!(first.len(), 32, "128 bits, the width generate_install_id documents");
        assert!(first.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_eq!(store.get().install, first, "the document holds the id");

        let (mut reopened, report) = open(fixture.root());
        assert!(!report.has_problems());
        assert_eq!(ensure_install(&mut reopened), first, "a relaunch keeps the installation");
        let text = std::fs::read_to_string(path(fixture.root())).expect("the settings file");
        assert!(text.contains(&first), "the non-secret id is allowed in the settings file");
    }

    /// Clear cache & local data empties this phone's own choices and keeps the one that
    /// describes the phone: the reference's list leaves the appearance preference out, and the
    /// installation id is not device-local data to wipe but the name this installation pairs
    /// under — dropping it would make the next pairing revoke nothing.
    /// SL-J11 phase 2: a file written before the source choice existed infers it once from the
    /// pairing it records. A phone paired with no desktop keeps reading its own library, and the
    /// answer is written, so a later switch is the person's and not re-inferred.
    #[test]
    fn an_unpaired_phone_migrates_to_its_own_library_and_keeps_the_answer() {
        let fixture = Fixture::new("phone-source-migrate-phone");
        std::fs::write(path(fixture.root()), "schema_version = 1\n\n[appearance]\ntheme = \"paper\"\n").expect("a writable fixture");

        let (mut store, report) = open(fixture.root());
        assert!(!report.has_problems());
        assert!(migrate_sources(&mut store), "a file from before the choice existed gains one");
        assert_eq!(
            store.get().library_source(),
            LibrarySource::Phone,
            "a phone that never paired reads its own library"
        );
        assert_eq!(store.get().active_source(), ActiveSource::Phone);
        let written = std::fs::read_to_string(path(fixture.root())).expect("the settings file");
        assert!(written.contains("library = \"phone\""), "the choice is in the file:\n{written}");
        assert!(
            written.contains("active = \"phone\""),
            "and the active source beside it:\n{written}"
        );

        let (mut reopened, _) = open(fixture.root());
        assert!(
            !migrate_sources(&mut reopened),
            "a file that already holds the choice is not migrated twice"
        );
        assert_eq!(reopened.get().library_source(), LibrarySource::Phone);
    }

    /// The migration a paired phone gets: both libraries are configured, this phone's own one is
    /// the active source (the shell has never read the desktop's), and the pairing it recorded —
    /// address, port and the device name the server gave — is left exactly as it was.
    #[test]
    fn a_paired_phone_migrates_to_both_and_never_resets_the_pairing() {
        let fixture = Fixture::new("phone-source-migrate-both");
        let text = "schema_version = 1\n\n[appearance]\ntheme = \"paper\"\n\n[desktop]\nhost = \"192.0.2.10\"\nport = 47831\ndevice = \"Sortlens phone\"\n";
        std::fs::write(path(fixture.root()), text).expect("a writable fixture");

        let (mut store, report) = open(fixture.root());
        assert!(!report.has_problems());
        let paired = store.get().desktop.clone();
        assert!(paired.paired(), "the file records the pairing it was given");

        assert!(migrate_sources(&mut store));
        assert_eq!(
            store.get().library_source(),
            LibrarySource::Both,
            "a paired phone has both libraries configured"
        );
        assert_eq!(
            store.get().active_source(),
            ActiveSource::Phone,
            "and reads its own until the person asks otherwise"
        );
        assert_eq!(store.get().desktop, paired, "the migration writes no part of the pairing");

        let (mut reopened, _) = open(fixture.root());
        assert_eq!(reopened.get().desktop, paired, "a relaunch still has the pairing");
        assert_eq!(reopened.get().library_source(), LibrarySource::Both);

        // The person switches to the desktop in Both mode: the file's own choice wins over the
        // migration's default, and the pairing is still there afterwards.
        reopened.update(|prefs| prefs.sources.active = ActiveSource::Server.id().to_owned());
        reopened.flush().expect("the settings file is writable");
        let (reopened, _) = open(fixture.root());
        assert_eq!(reopened.get().active_source(), ActiveSource::Server);
        assert_eq!(reopened.get().desktop, paired);
    }

    /// A choice is only as real as the library behind it: a stored server choice whose desktop was
    /// forgotten reads as the phone's own library, and a server-only choice can never answer
    /// "read this phone" — the configured source is the one that decides.
    #[test]
    fn a_server_choice_is_honoured_only_while_a_desktop_is_configured() {
        let fixture = Fixture::new("phone-source-server");
        let text = "schema_version = 1\n\n[sources]\nlibrary = \"server\"\nactive = \"phone\"\n";
        std::fs::write(path(fixture.root()), text).expect("a writable fixture");
        let (store, _) = open(fixture.root());
        assert_eq!(
            store.get().library_source(),
            LibrarySource::Phone,
            "a server with no desktop configured is not a library to read"
        );
        assert_eq!(store.get().active_source(), ActiveSource::Phone);

        // With the desktop in the file, the same choice names it, and a server-only mode runs on
        // it whatever the stored active id says.
        let text =
            "schema_version = 1\n\n[desktop]\nhost = \"192.0.2.10\"\nport = 47831\n\n[sources]\nlibrary = \"server\"\nactive = \"phone\"\n";
        std::fs::write(path(fixture.root()), text).expect("a writable fixture");
        let (store, _) = open(fixture.root());
        assert_eq!(store.get().library_source(), LibrarySource::Server);
        assert_eq!(store.get().active_source(), ActiveSource::Server);

        // An id from a later build is not a source this one knows: it reads as the inferred
        // default, and the migration replaces it with the id it does know.
        let text = "schema_version = 1\n\n[sources]\nlibrary = \"cloud\"\n";
        std::fs::write(path(fixture.root()), text).expect("a writable fixture");
        let (mut store, _) = open(fixture.root());
        assert_eq!(store.get().library_source(), LibrarySource::Phone);
        assert!(migrate_sources(&mut store));
        let written = std::fs::read_to_string(path(fixture.root())).expect("the settings file");
        assert!(
            !written.contains("cloud"),
            "an id this build does not name is replaced by one it does:\n{written}"
        );
        assert!(written.contains("library = \"phone\""), "{written}");
    }

    /// Clearing this phone's local data forgets the pairing, so it forgets the source choice that
    /// named it: the file must not go on claiming a desktop the vault no longer has a token for.
    #[test]
    fn clearing_the_local_data_forgets_the_source_choice_too() {
        let fixture = Fixture::new("phone-source-clear");
        let text =
            "schema_version = 1\n\n[desktop]\nhost = \"192.0.2.10\"\nport = 47831\n\n[sources]\nlibrary = \"both\"\nactive = \"server\"\n";
        std::fs::write(path(fixture.root()), text).expect("a writable fixture");

        let (mut store, _) = open(fixture.root());
        assert_eq!(store.get().library_source(), LibrarySource::Both);
        clear_local_data(&mut store);
        store.flush().expect("the settings file is writable");

        let (reopened, _) = open(fixture.root());
        assert!(!reopened.get().desktop.paired(), "the pairing this choice named is gone");
        assert_eq!(reopened.get().library_source(), LibrarySource::Phone);
        assert_eq!(reopened.get().active_source(), ActiveSource::Phone);
    }

    #[test]
    fn clearing_the_local_data_forgets_the_searches_the_grid_and_the_desktop() {
        let fixture = Fixture::new("phone-settings-clear");
        let (mut store, _) = open(fixture.root());
        let install = ensure_install(&mut store);
        store.set(PhonePrefs {
            appearance: Appearance {
                theme: "paper".into(),
                density: "roomy".into(),
                ..Appearance::default()
            },
            library: Library {
                sort: Sort::Rating.id().into(),
                columns: Some(3),
            },
            desktop: DesktopPrefs {
                host: "192.0.2.10".into(),
                port: 47_831,
                token: String::new(),
                device: "Sortlens phone".into(),
                tls: String::new(),
            },
            sources: Sources::default(),
            install: install.clone(),
            search: Search {
                recents: vec!["beach".into(), "dunes".into()],
            },
        });
        store.flush().expect("the settings file is writable");

        clear_local_data(&mut store);
        store.flush().expect("the settings file is writable");

        let (reopened, report) = open(fixture.root());
        assert!(!report.has_problems(), "the cleared file still reads cleanly");
        let kept = reopened.get();
        assert!(kept.search.recents.is_empty(), "the searches the person typed are gone");
        assert_eq!(kept.library.sort, Library::default().sort, "the grid opens in its own order again");
        assert_eq!(
            kept.library.columns,
            Some(0),
            "the stored pinch is replaced by a count no step names, which is how the file spells None"
        );
        assert_eq!(kept.desktop, DesktopPrefs::default(), "the desktop is forgotten");
        assert_eq!(kept.install, install, "the installation keeps the id it pairs under");
        assert_eq!(
            kept.appearance.theme, "paper",
            "the appearance is kept, as the reference's list says"
        );
        assert_eq!(kept.appearance.density, Density::default().id(), "but the other appearance ids go");
        let shell = applied(&reopened);
        assert!(shell.recent_searches.is_empty(), "a relaunch opens on the empty Recents page");
        assert_eq!(shell.sort, Sort::Natural, "and on the default order");
        assert!(shell.phone_columns.is_none(), "with the grid at the width's own count");
    }

    /// The Library source page's two questions become the file's two ids (SL-J11): the mode says
    /// which libraries are set up, and the active id which of them the shell reads. The mode is the
    /// floor — a server-only phone reads the desktop whatever the active id says — so the page's
    /// switch only means something while both are configured.
    #[test]
    fn the_library_source_page_writes_down_its_mode_and_the_library_it_opens() {
        let fixture = Fixture::new("phone-source-page");
        let (mut store, _) = open(fixture.root());
        store.set(PhonePrefs {
            desktop: DesktopPrefs {
                host: "192.0.2.10".into(),
                port: 47_831,
                token: String::new(),
                device: "Sortlens phone".into(),
                tls: String::new(),
            },
            ..PhonePrefs::default()
        });
        store.flush().expect("the settings file is writable");
        let _ = migrate_sources(&mut store);

        // Both set up, this phone's library open: which one is being read is the active id alone.
        assert!(record(&mut store, &Action::ChooseLibraryMode(LibraryMode::Both)));
        assert!(record(&mut store, &Action::OpenLibrary(LibraryOpen::Server)));
        store.flush().expect("the settings file is writable");
        let written = std::fs::read_to_string(path(fixture.root())).expect("the settings file");
        assert!(written.contains("library = \"both\""), "the mode is written down:\n{written}");
        assert!(
            written.contains("active = \"server\""),
            "and so is the library it opens:\n{written}"
        );
        let (reopened, _) = open(fixture.root());
        assert_eq!(reopened.get().library_source(), LibrarySource::Both);
        assert_eq!(reopened.get().active_source(), ActiveSource::Server);
        let shell = applied(&reopened);
        assert_eq!(shell.library_mode, LibraryMode::Both, "the page ticks both configured");
        assert_eq!(shell.library_open, LibraryOpen::Server, "and the desktop, which is the open one");

        // A mode that names one library also opens it: choosing this phone's own library leaves no
        // active id pointing at a desktop the mode no longer reads.
        let mut store = reopened;
        assert!(record(&mut store, &Action::ChooseLibraryMode(LibraryMode::Phone)));
        store.flush().expect("the settings file is writable");
        let (phone, _) = open(fixture.root());
        assert_eq!(phone.get().library_source(), LibrarySource::Phone);
        assert_eq!(phone.get().active_source(), ActiveSource::Phone);

        // A server-only mode reads the desktop whatever the active id says, so the switch is the
        // mode's answer rather than the page's.
        let mut store = phone;
        assert!(record(&mut store, &Action::ChooseLibraryMode(LibraryMode::Server)));
        assert!(record(&mut store, &Action::OpenLibrary(LibraryOpen::Phone)));
        store.flush().expect("the settings file is writable");
        let (server, _) = open(fixture.root());
        assert_eq!(server.get().active_source(), ActiveSource::Server, "the mode outranks the stale id");
        assert_eq!(applied(&server).library_open, LibraryOpen::Server);
    }
}
