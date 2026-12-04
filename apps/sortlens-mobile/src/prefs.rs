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
use sortlens_ui::{Action, Density, GridMode, Motion, ThemeKind, UiState, i18n};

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
    /// Which library the phone's whole shell reads (SL-J11).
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

/// Which library the phone's whole shell reads (SL-J11): this phone's own catalog, the paired
/// desktop's, or both configured with one active at a time.
///
/// A fresh phone reads its own library. A phone that already held a pairing has told this app it
/// wants the desktop, so the first launch of a build that knows this question records `Both` with
/// the server active rather than silently throwing that pairing away (see [`adopt_sources`]).
/// `Both` never means one merged library: each source keeps its own identity and cache, and
/// exactly one is active — [`ActiveSource`] is the type that cannot say `Both`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySource {
    /// The catalog in this app's own data directory.
    Phone,
    /// The paired desktop's library, read over the paired wire.
    Server,
    /// Both configured, one active at a time.
    Both,
}

impl LibrarySource {
    /// Every answer the first-run question and Settings offer, in the order they are offered.
    pub const ALL: [Self; 3] = [Self::Phone, Self::Server, Self::Both];

    /// The id this file keeps. Stable: it is written into `config.toml`, so an id names the same
    /// answer on every launch and on every platform.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::Server => "server",
            Self::Both => "both",
        }
    }

    /// Parse a stored id. An unknown id is `None` rather than a default, so a file written by a
    /// later build is answered by the migration and left alone for the build that understands it.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.id() == id)
    }
}

/// The one library the shell is reading right now.
///
/// `Both` is a configuration, never a state: the shell always reads exactly one library, so this
/// type has no `Both` and a merged timeline cannot arrive by accident.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveSource {
    /// This phone's own catalog.
    Phone,
    /// The paired desktop's library.
    Server,
}

impl ActiveSource {
    /// Every source the chip can switch to.
    pub const ALL: [Self; 2] = [Self::Phone, Self::Server];

    /// The id this file keeps.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::Server => "server",
        }
    }

    /// Parse a stored id; an unknown one is `None`, answered by the migration like
    /// [`LibrarySource::parse`].
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.id() == id)
    }
}

/// The library-source choices this document records: which libraries are configured, and which one
/// is active.
///
/// An empty id means "never asked", which is what [`adopt_sources`] answers once; an id that is
/// present is the person's answer and is never rewritten. Empty rather than absent because the
/// document has no null: a key written once can only be changed by writing a value, so the
/// sentinel is what lets Clear cache & local data take the answer back. The pairing itself lives
/// in [`DesktopPrefs`] and the vault, not here, so choosing a source cannot move or reset it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sources {
    /// The [`LibrarySource`] id, empty before this build recorded one.
    pub mode: String,
    /// The [`ActiveSource`] id. Read when the mode configures two libraries; a single-library
    /// mode decides by itself, so a stale id here cannot make the shell read an unconfigured source.
    pub active: String,
}

impl Sources {
    /// The libraries this phone has configured: the recorded answer, or — when this document has
    /// never said — the one the pairing suggests, because a paired phone has already chosen the
    /// desktop. An id this build cannot read answers the same way and stays in the file.
    #[must_use]
    pub fn library_source(&self, paired: bool) -> LibrarySource {
        LibrarySource::parse(&self.mode).unwrap_or(if paired { LibrarySource::Both } else { LibrarySource::Phone })
    }

    /// The one library the shell reads now. A single-library mode answers by itself, so a stale
    /// active id cannot make the shell read a source that is not configured; `Both` uses the
    /// recorded active id and starts on the server when the phone can see one.
    #[must_use]
    pub fn active_source(&self, paired: bool) -> ActiveSource {
        match self.library_source(paired) {
            LibrarySource::Phone => ActiveSource::Phone,
            LibrarySource::Server => ActiveSource::Server,
            LibrarySource::Both => {
                ActiveSource::parse(&self.active).unwrap_or(if paired { ActiveSource::Server } else { ActiveSource::Phone })
            }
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
        // A count another build wrote is not a step this one can paint, so it falls back to the
        // width's own answer rather than to a grid the pinch could not leave.
        ui.phone_columns = self
            .library
            .columns
            .and_then(|columns| sortlens_ui::phone_grid_step(usize::from(columns)));
    }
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

/// Record which library the shell reads, once, for a document that has never said.
///
/// A phone holding a pairing has already answered this question by pairing: it becomes `Both` with
/// the server active, so the desktop it chose is still one tap away instead of being demoted to an
/// unpaired phone. A phone without one keeps its own library. `paired` is this launch's answer —
/// the vault holds the token, not this document — and a pairing is never written here, so the
/// migration cannot unpair a phone.
///
/// A recorded mode is the person's answer and is never rewritten, including an id from a later
/// build (the reader falls back, the writer leaves it for the build that understands it). Returns
/// true only when this call changed the document, so a launch with nothing to learn writes nothing.
pub(crate) fn adopt_sources(store: &mut SettingsStore<PhonePrefs>, paired: bool) -> bool {
    if !store.get().sources.mode.is_empty() {
        return false;
    }
    let sources = store.get().sources.clone();
    let library = sources.library_source(paired);
    let active = sources.active_source(paired);
    store.update(|prefs| {
        prefs.sources.mode = library.id().to_owned();
        prefs.sources.active = active.id().to_owned();
    });
    true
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
        // The source answer is part of what the pairing meant: with the desktop forgotten there is
        // no second library to configure, so the next launch migrates to this phone again.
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
            sources: Sources {
                mode: LibrarySource::Both.id().to_owned(),
                active: ActiveSource::Server.id().to_owned(),
            },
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
        assert_eq!(
            kept.sources,
            Sources::default(),
            "the source answer goes with the pairing it came from, and the next launch migrates again"
        );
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

    /// Which library the whole shell reads (SL-J11) is one recorded answer, migrated from what
    /// this phone already knew: a phone holding a pairing becomes `Both` with the server active,
    /// a phone without one stays on its own library, and the migration never rewrites a pairing.
    #[test]
    fn the_library_source_migrates_from_the_pairing_and_keeps_it() {
        let fixture = Fixture::new("phone-sources-migrate");
        let (mut store, _) = open(fixture.root());
        store.set(PhonePrefs {
            desktop: DesktopPrefs {
                host: "192.0.2.10".into(),
                port: 47_831,
                device: "Sortlens phone".into(),
                ..DesktopPrefs::default()
            },
            ..PhonePrefs::default()
        });
        assert!(adopt_sources(&mut store, true), "an unrecorded answer is written once");
        assert_eq!(store.get().sources.library_source(true), LibrarySource::Both);
        assert_eq!(store.get().sources.active_source(true), ActiveSource::Server);
        assert_eq!(store.get().desktop.host, "192.0.2.10", "the pairing is kept, not reset");
        assert_eq!(store.get().desktop.device, "Sortlens phone");
        assert!(!adopt_sources(&mut store, true), "a recorded answer is not rewritten");
        store.flush().expect("the settings file is writable");

        let (reopened, report) = open(fixture.root());
        assert!(!report.has_problems());
        assert_eq!(
            reopened.get().sources.library_source(true),
            LibrarySource::Both,
            "and it survives a restart"
        );

        let unpaired = Fixture::new("phone-sources-unpaired");
        let (mut store, _) = open(unpaired.root());
        assert!(adopt_sources(&mut store, false));
        assert_eq!(store.get().sources.library_source(false), LibrarySource::Phone);
        assert_eq!(store.get().sources.active_source(false), ActiveSource::Phone);
    }

    /// The recorded answer is the person's own: a phone that chose its own library keeps it after
    /// a pairing, one that chose the server keeps it while the desktop is away, and `Both` keeps
    /// exactly one active source.
    #[test]
    fn a_recorded_source_choice_outranks_the_migration() {
        let fixture = Fixture::new("phone-sources-choice");
        let chosen = PhonePrefs {
            sources: Sources {
                mode: LibrarySource::Phone.id().to_owned(),
                active: ActiveSource::Server.id().to_owned(),
            },
            ..PhonePrefs::default()
        };
        let store = round_trip(&fixture, &chosen);
        assert_eq!(
            store.get().sources.library_source(true),
            LibrarySource::Phone,
            "a pairing does not flip a choice the person made"
        );
        assert_eq!(
            store.get().sources.active_source(true),
            ActiveSource::Phone,
            "one source is active by itself"
        );

        let both = PhonePrefs {
            sources: Sources {
                mode: LibrarySource::Both.id().to_owned(),
                active: ActiveSource::Phone.id().to_owned(),
            },
            ..PhonePrefs::default()
        };
        let store = round_trip(&fixture, &both);
        assert_eq!(store.get().sources.library_source(true), LibrarySource::Both);
        assert_eq!(
            store.get().sources.active_source(true),
            ActiveSource::Phone,
            "Both keeps one active at a time"
        );
        // A document that recorded the mode and no active id: `None` cannot be written over a
        // count an earlier write left, so this case gets its own file.
        let no_active = Fixture::new("phone-sources-no-active");
        let store = round_trip(
            &no_active,
            &PhonePrefs {
                sources: Sources {
                    mode: LibrarySource::Both.id().to_owned(),
                    active: String::new(),
                },
                ..PhonePrefs::default()
            },
        );
        assert_eq!(
            store.get().sources.active_source(true),
            ActiveSource::Server,
            "Both without an answer starts on the server it can see"
        );
        assert_eq!(
            store.get().sources.active_source(false),
            ActiveSource::Phone,
            "and on this phone when it cannot"
        );
    }

    /// Every id the two types name comes back as itself, and an id from a later build (or a file
    /// with no `[sources]` section at all) reads as the migration's answer instead of damaging
    /// the file — the same rule every other id in this document follows.
    #[test]
    fn an_unknown_source_id_reads_as_the_migration() {
        let fixture = Fixture::new("phone-sources-unknown");
        for source in LibrarySource::ALL {
            let prefs = PhonePrefs {
                sources: Sources {
                    mode: source.id().to_owned(),
                    active: ActiveSource::Server.id().to_owned(),
                },
                ..PhonePrefs::default()
            };
            assert_eq!(
                round_trip(&fixture, &prefs).get().sources.library_source(true),
                source,
                "library source {}",
                source.id()
            );
        }
        for active in ActiveSource::ALL {
            let prefs = PhonePrefs {
                sources: Sources {
                    mode: LibrarySource::Both.id().to_owned(),
                    active: active.id().to_owned(),
                },
                ..PhonePrefs::default()
            };
            assert_eq!(
                round_trip(&fixture, &prefs).get().sources.active_source(true),
                active,
                "active source {}",
                active.id()
            );
        }

        std::fs::write(
            path(fixture.root()),
            "schema_version = 1\n\n[sources]\nmode = \"wat\"\nactive = \"wat\"\n",
        )
        .expect("a writable fixture");
        let (mut store, report) = open(fixture.root());
        assert!(!report.has_problems(), "an unknown id is not a damaged file");
        assert_eq!(store.get().sources.library_source(true), LibrarySource::Both);
        assert_eq!(store.get().sources.active_source(true), ActiveSource::Server);
        assert_eq!(
            store.get().sources.library_source(false),
            LibrarySource::Phone,
            "an unpaired phone falls back to its own library"
        );
        assert!(
            !adopt_sources(&mut store, true),
            "an id from a later build is read, not overwritten by this one"
        );
        let kept = std::fs::read_to_string(path(fixture.root())).expect("the settings file");
        assert!(kept.contains("wat"), "the later build's id stays in the file:\n{kept}");
    }
}
