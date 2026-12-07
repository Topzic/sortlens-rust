//! L5: the egui shell.
//!
//! M0 surface: colour tokens, the five presets, the five-surface shell and the dialogs that
//! M0 needs (settings, about). Grid, lightbox and the review surfaces land in later milestones.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo, clippy::unimplemented)]

pub mod a11y;
pub mod charts;
pub mod font_manifest;
pub mod fonts;
mod format;
pub mod i18n;
pub mod icons;
pub mod keymap;
pub mod places;
pub mod sharpness;
pub mod shell;
pub mod theme;
pub mod thumbs;

pub use shell::{
    Action, DeviceRow, DownloadProgressState, LibraryChoice, LinkState, PHONE_GRID_COLUMNS, PHONE_GRID_STEPS, REMOTE_THUMB_LIMIT,
    RemoteBrowse, RemoteRow, RemoteSaved, RightTab, SendAttempt, SendCandidate, SendNetwork, SendSurface, ServerSurface, ShareChoiceRow,
    ShareRenditionKind, ShareSheetPhase, ShareSheetState, Source, UiState, VIEWER_FULL_TIER, VIEWER_PREVIEW_TIER, View,
    ViewerOriginalState, ViewerTier, phone_grid_step, phone_pinch_columns, show, toggle_compare,
};
pub use theme::{Density, GridMode, Motion, ThemeKind, Tokens, apply};
pub use thumbs::{CellPaint, PREVIEW_TIER_FLOOR, RemoteWant, Thumbnails};

/// Crate version, from `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
