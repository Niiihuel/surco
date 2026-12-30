# Third-Party Notices

Surco is under the MIT License (`LICENSE`). It has or uses the work of others, each under its own.

## Stopify

- **Location:** `Engine/core`, a copy of its engine that this app changed: the queue and what keeps it are
  Stopify's, and Deezer, Spotify and the videos are not
- **Upstream:** https://github.com/myself-tsuki/Stopify
- **License:** MIT License, Copyright (c) 2026 Shashwat (`Engine/core/LICENSE`)

## Rust crates

- **Location:** not in this repository; `Engine/Cargo.lock` pins them and Cargo brings them from crates.io
- **License:** permissive ones, whole in `Engine/THIRD_PARTY_LICENSES.md`, which goes with any copy of the built app.
  `Engine/about.toml` says how it is made

## Morphglass

- **Location:** not in this repository; the build brings it from https://github.com/Niiihuel/Morphglass
- **License:** MIT License, with its own `THIRD_PARTY_NOTICES.md`

## FFmpeg

- **Location:** not in this repository. The app is linked to it through Morphglass, to play the video of a song: on Linux to
  the system's own copy, and on Windows to the libraries that go beside it (`av*.dll`, `sw*.dll`), which can be replaced by
  others of the same version
- **Upstream:** https://ffmpeg.org. Those of Windows are the shared ones of https://github.com/FFmpeg-Builds/FFmpeg-Builds,
  without changes, from the release that `.github/actions/windows/action.yml` names, which also has how they are built
- **License:** LGPL 2.1 or later, or GPL, as each distribution builds it. Those of Windows, LGPL 3 or later
  (`FFmpeg-LICENSE.txt` in the package)

## SDL

- **Location:** not in this repository. The window on Linux, from the system's own copy, and on Windows, from the `SDL3.dll`
  that goes beside the app
- **Upstream:** https://github.com/libsdl-org/SDL
- **License:** zlib License, Copyright (C) 1997-2026 Sam Lantinga

## Visual C++ Runtime

- **Location:** not in this repository. In the package of Windows (`msvcp140.dll`, `vcruntime140*.dll`), without changes
- **License:** Microsoft's own, which lets an app take them with it

## Phosphor Icons

- **Location:** `Resources/Symbols`, converted by `Resources/symbols.py`, except `quote.bubble`, which joins two of them
- **Upstream:** https://github.com/phosphor-icons/core
- **License:** MIT License, Copyright (c) 2023 Phosphor Icons (`Resources/Symbols/LICENSE`)

## Simple Icons

- **Location:** `deezer` in `Resources/Symbols`, converted by `Resources/symbols.py`
- **Upstream:** https://github.com/simple-icons/simple-icons
- **License:** CC0 1.0 Universal

## svgl

- **Location:** `spotify`, `apple-music` and `tidal` in `Resources/Symbols`, converted by `Resources/symbols.py`
- **Upstream:** https://github.com/pheralb/svgl
- **License:** MIT License, Copyright (c) 2022 Pablo Hdez (`Resources/Symbols/LICENSE.svgl`)

## dashboard-icons

- **Location:** `qobuz` in `Resources/Symbols`, drawn after theirs by `Resources/symbols.py`
- **Upstream:** https://github.com/homarr-labs/dashboard-icons
- **License:** Apache License 2.0

## LyricsPlus

- **Location:** a service that the engine asks for the words of a song and when each is sung (`Engine/src/lyrics.rs`).
  Nothing of it is in this repository
- **Upstream:** https://github.com/ibratabian17/LyricsPlus

## Google Translate

- **Location:** a service that the engine asks what the words of a song mean, once somebody turns the translation on
  (`Engine/src/lyrics.rs`). Nothing of it is in this repository

## spot-secrets-go

- **Location:** a file that the engine reads from the network to open a session of Spotify
  (`Engine/core/src/spotify/session.rs`), and the last of its numbers that is there for when that fails
- **Upstream:** https://github.com/xyloflake/spot-secrets-go

## librespot

- **Location:** `Engine/core/vendor/librespot-core` and `Engine/core/vendor/librespot-oauth`, copies of the crates
  0.8.0 that the downloads of Spotify use to ask for the song and for the key that opens it, the way zotify asks
- **Upstream:** https://github.com/librespot-org/librespot
- **License:** MIT License, Copyright (c) 2019 librespot Org (`Engine/core/vendor/librespot-core/src/lib.rs` says so,
  and `Engine/THIRD_PARTY_LICENSES.md` has the whole of it with the other crates)
- **Changed:** `check_catalogue` does not end the process for an account without a subscription, whose songs of the
  web player and whose downloads are both heard at 160 kbit/s; the build does not read a git repository; an iPhone is
  asked for its version without `sysinfo`; and the OAuth crate asks for no provider of its own, for the flow that is
  never used here

## deezer-downloader

- **Location:** a flow, not code: the licence, the answer of the media API and the Blowfish stripes of a download of
  Deezer are asked the same way it does (`Engine/core/src/deezer/download.rs`, `Engine/core/src/downloads.rs`)
- **Upstream:** https://github.com/kmille/deezer-downloader
- **License:** MIT License

## zotify

- **Location:** a flow, not code: the encrypted Ogg Vorbis, the key of the song and the bytes of Spotify's own page are
  asked the same way it does (`Engine/core/src/spotify/libre.rs`, `Engine/core/src/downloads.rs`)
- **Upstream:** https://github.com/Googolplexed0/zotify

## cdm-host

- **Location:** vendored (with local changes to close each track's CDM session before the next, record usable KIDs, support CBCS patterns and decrypt batches in parallel threads) at
  `Engine/core/vendor/cdm-host/` and used by `Engine/core/src/spotify/native_cdm.rs` to host the
  Chromium-family Widevine CDM already installed on the user's computer — no `.wvd` and no CDM binary
  bundled by Surco
- **Upstream:** https://github.com/Kopuz-org/cdm-host
- **License:** MIT License, Copyright (c) 2026 kopuz contributors (full text in its `LICENSE`)

## MediaHarbor

- **Location:** nowhere in this repository. It was reviewed for its architecture and public protocol
  shapes (`Documentation/MediaHarbor.md`): the Tidal PKCE OAuth flow and stream manifest tiers, the Qobuz
  login token/`X-App-Id` capture and bundle signing secret layout, and Apple Music's Widevine rendition
  split. No MediaHarbor code is copied, renamed or translated; Tidal and Qobuz clients (`tidal/`, `qobuz.rs`)
  are original MIT implementations of those protocols.
- **Upstream:** https://github.com/MediaHarbor/mediaharbor
- **License:** GNU General Public License 3.0 or later. Surco is MIT, so none of its code is used here,
  renamed or otherwise; the sample decryption (`Engine/core/src/spotify/mp4.rs`, ISO/IEC 23001-7)
  and the `.wvd` parser (`Engine/core/src/spotify/widevine.rs`, the container's public layout) are
  written from their specifications

## Trademarks

Deezer is a trademark of Deezer SA. Spotify is a trademark of Spotify AB. Tidal is a trademark of TIDAL Music AS. Qobuz is a trademark of Qobuz SAS. YouTube, YouTube Music and Google Translate are trademarks of Google LLC. Apple,
Apple Music, AirPlay, Dynamic Island, iPhone, iPad and macOS are trademarks of Apple Inc. WhatsApp, Telegram, X and
Facebook, and their marks where a link is shared, belong to their owners, as do those of Deezer and Spotify where one
chooses between them. This project is not affiliated with any of
them, nor endorsed or sponsored by them.
