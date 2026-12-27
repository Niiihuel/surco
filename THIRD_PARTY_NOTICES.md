# Third-Party Notices

Surco is under the MIT License (`LICENSE`). It has or uses the work of others, each under its own.

## Stopify

- **Location:** `Engine/stopify`, a copy of its engine that this app changed: the library, the playlists, the
  suggestions, signing in, and YouTube, which is not of Stopify
- **Upstream:** https://github.com/myself-tsuki/Stopify
- **License:** MIT License, Copyright (c) 2026 Shashwat (`Engine/stopify/LICENSE`)

## Rust crates

- **Location:** not in this repository; `Engine/Cargo.lock` pins them and Cargo brings them from crates.io
- **License:** permissive ones, whole in `Engine/THIRD_PARTY_LICENSES.md`, which goes with any copy of the built app.
  `Engine/about.toml` says how it is made

## Morphglass

- **Location:** not in this repository; the build brings it from https://github.com/Niiihuel/Morphglass
- **License:** MIT License, with its own `THIRD_PARTY_NOTICES.md`

## FFmpeg

- **Location:** not in this repository nor in the packages. On Linux the app is linked to the system's own copy, through
  Morphglass, to play the video of a song
- **Upstream:** https://ffmpeg.org
- **License:** LGPL 2.1 or later, or GPL, as each distribution builds it

## Phosphor Icons

- **Location:** `Resources/Symbols`, converted by `Resources/symbols.py`, except `quote.bubble`, which joins two of them
- **Upstream:** https://github.com/phosphor-icons/core
- **License:** MIT License, Copyright (c) 2023 Phosphor Icons (`Resources/Symbols/LICENSE`)

## LyricsPlus

- **Location:** a service that the engine asks for the words of a song and when each is sung (`Engine/src/lyrics.rs`).
  Nothing of it is in this repository
- **Upstream:** https://github.com/ibratabian17/LyricsPlus

## Google Translate

- **Location:** a service that the engine asks what the words of a song mean, once somebody turns the translation on
  (`Engine/src/lyrics.rs`). Nothing of it is in this repository

## spot-secrets-go

- **Location:** a file that the engine reads from the network to open a session (`Engine/stopify/src/session.rs`).
  Nothing of it is in this repository
- **Upstream:** https://github.com/xyloflake/spot-secrets-go

## Trademarks

Spotify is a trademark of Spotify AB. YouTube, YouTube Music and Google Translate are trademarks of Google LLC. Apple,
Apple Music, AirPlay, Dynamic Island, iPhone, iPad and macOS are trademarks of Apple Inc. WhatsApp, Telegram, X and
Facebook, and their marks where a link is shared, belong to their owners. This project is not affiliated with any of
them, nor endorsed or sponsored by them.
