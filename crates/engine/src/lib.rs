//! Surco's UI-agnostic engine: playback orchestration, catalog/network backend,
//! offline library, state machine, localization, sync, video frame scheduling,
//! and atomic file persistence.

#[cfg(target_os = "android")]
mod android_system;
#[cfg(any(target_os = "android", test))]
mod android_media;
#[cfg(any(target_os = "ios", test))]
pub mod ios_media;
#[cfg(target_os = "ios")]
mod ios_system;
#[cfg(any(target_os = "ios", target_os = "android", test))]
mod now_playing;
pub mod backend;
pub mod clip;
pub mod handoff;
pub mod i18n;
pub mod import;
pub mod library;
pub mod media_keys;
pub mod motion;
pub mod paths;
pub mod player;
pub mod recognize;
pub mod replay;
pub mod room;
pub mod scrobble;
pub mod sponsorblock;
pub mod state;
pub mod storage;
pub mod together;
pub mod types;
pub mod update;

pub use types::{
    Color, Point, RasterImage, RasterImageFormat, SurfaceFrame, TableSort, UiAction, Wake,
    MOTION_MOVE_MS, SIDE_RAIL_WIDTH, noop_wake,
};
