<img src="Resources/icon.png" width="96" alt="">

# Surco

A music player for Linux, macOS, Android, iPhone and iPad, made with
[Morphglass](https://github.com/Niiihuel/Morphglass). All of its interface is C++ and is the same everywhere; each
system only has a small host in `Platform`. Windows waits for the kit's text and pictures there.

- Covers that melt into their own color, in the pages, in the player and on the lock screen.
- Music from Spotify, with an account, or from YouTube, without one: the settings choose, and the pages and the search
  follow. With YouTube the library is only on the device.
- Lyrics that follow the voice, word by word, and their translation: that of Spotify or, where it has none, that of
  Google, which only gets the words once the translation is turned on.
- The video of a song behind its player, where it has one: Spotify's loop, or a stretch of the official video in
  YouTube. Not on Android yet.
- The queue, the devices of the account, the library and the search.
- Playlists to make, edit, fill with suggestions, share and delete.
- Settings, and an update to the next version from the app itself on Linux and macOS.
- The controls of each system: the lock screen, the control panel, the Dynamic Island and the media keys.

This is Surco written again from nothing, and it counts its versions from 0.0.1. The one before it, up to 1.2.0, was
another app, in Rust: it needed no account, and its library does not come over to this one. Its code is in the tags from
`v1.2.0` back, under the GPL-3.0.

## Build

Morphglass comes from a checkout beside this one (`../UIKit-components`, or where `MORPHGLASS` says), or else from
GitHub. It takes CMake, Ninja, Python and a C++20 compiler. On Linux it also takes SDL 3.4 and FFmpeg 7.1 or later,
which the built app needs too, of the same major version.

The engine in `Engine` is written in Rust, on a copy of [Stopify](https://github.com/myself-tsuki/Stopify)'s that is in
`Engine/stopify`. The demo does without it, with songs, covers and words that are made up: no network, account or sound.

| System | Demo | With the engine |
|---|---|---|
| Linux | `cmake -G Ninja -B .build/linux -DCMAKE_BUILD_TYPE=Release -DMUSIC_DEMO=ON && ninja -C .build/linux MusicDemo` | the same without `-DMUSIC_DEMO=ON`, and `Music` |
| macOS | `Platform/Apple.sh --demo` | `Platform/Apple.sh` |
| iPhone and iPad | `Platform/Apple.sh --simulator --demo` | `TEAM=… Platform/Apple.sh --iphone` |
| Android | `Platform/Android/build.sh --demo --install` | `Platform/Android/build.sh --install` |

## Before using it

- It is an experiment to learn from and to try Morphglass, **not an official app**. It is not affiliated with Spotify,
  YouTube, Google or Apple, nor endorsed by them, and all trademarks belong to their owners.
- Spotify takes your own account, with Premium to play whole songs. It signs in on Spotify's own page, and the
  session stays on your device. On a computer that page opens in a browser of the app's own, which remembers you for the
  next time, Google account included, until you sign out in the app.
- It uses interfaces of Spotify and of YouTube that are not public, so it can stop working at any time, and using it may
  go against [Spotify's terms](https://www.spotify.com/legal/end-user-agreement/) or
  [YouTube's](https://www.youtube.com/t/terms). That is up to you, and at your own risk.
- YouTube refuses some devices for a while. The app says so then, and does nothing to get around it.
- Songs of Spotify are only decrypted by the DRM of each system, and nothing here breaks it. Stopify's engine can keep songs on
  disk, still encrypted; this app does not use that.

## Tests

`ninja -C .build/linux MusicTests && .build/linux/MusicTests` checks the colors taken from the covers, the picture of
the lock screen, the favorites, the playlists, the links and the settings. `cargo test` in `Engine` and in `Engine/stopify` checks the
engine.

## License

[MIT](LICENSE). What it takes from others, with their licenses, is in [Third-Party Notices](THIRD_PARTY_NOTICES.md).
