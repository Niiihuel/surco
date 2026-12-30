//! Apple Music catalog and library via amp-api, following [AppleMusicDecrypt](https://github.com/WorldObservationLog/AppleMusicDecrypt).
//!
//! Anyone can browse with the developer token taken from music.apple.com. Whoever signs in adds a `media-user-token` for
//! their library. Offline AAC uses the Widevine rendition and our own CDM (`widevine_dl`); the wrapper-lite,
//! Temari and fMP4 batch path remains for ALAC, which Apple only serves under FairPlay.

mod api;
mod catalog;
mod decrypt;
mod download;
mod fmp4;
mod hls;
mod library;
mod motion;
mod parse;
mod token;
pub(crate) mod widevine_dl;
mod wrapper;

pub(crate) use fmp4::*;
pub(crate) use motion::MOTION;

use std::sync::Arc;

use crate::Shared;

/// Injected before Apple's site runs, like Deezer's player hook.
pub const SCRIPT: &str = include_str!("../apple.js");

pub(crate) const SCHEME: &str = "apple-music:";

pub struct AppleMusic {
    pub(super) shared: Arc<Shared>,
    developer: tokio::sync::Mutex<Option<token::DeveloperToken>>,
}

impl std::ops::Deref for AppleMusic {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.shared
    }
}

impl AppleMusic {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared, developer: tokio::sync::Mutex::default() }
    }

    /// Offline AAC needs no wrapper; ALAC still does, for `/key` (and usually `/m3u8`).
    pub fn can_download(&self) -> bool {
        true
    }
}