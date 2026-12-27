# Morphglass Music

A music player made with [Morphglass](https://github.com/Niiihuel/Morphglass), to see the kit at work in a real app
on Linux, macOS, Android, iPhone and iPad. All of its interface is C++ and is the same everywhere; each system only
has a small host in `Platform`. Windows waits for the kit's text and pictures there.

- Covers that melt into their own color, in the pages, in the player and on the lock screen.
- Lyrics that follow the voice, word by word.
- The queue, the devices of the account, the library and the search.
- Playlists to make, edit, fill with suggestions, share and delete.
- The controls of each system: the lock screen, the control panel, the Dynamic Island and the media keys.

## Build

Morphglass comes from a checkout beside this one (`../UIKit-components`, or where `MORPHGLASS` says), or else from
GitHub. It takes CMake, Ninja, Python and a C++20 compiler.

The engine in `Engine` is written in Rust, on a copy of [Stopify](https://github.com/myself-tsuki/Stopify)'s that is in
`Engine/stopify`. The demo does without it, with songs, covers and words that are made up: no network, account or sound.

| System | Demo | With the engine |
|---|---|---|
| Linux | `cmake -G Ninja -B .build/linux -DCMAKE_BUILD_TYPE=Release -DMUSIC_DEMO=ON && ninja -C .build/linux MusicDemo` | the same without `-DMUSIC_DEMO=ON`, and `Music` |
| macOS | `Platform/Apple.sh --demo` | `Platform/Apple.sh` |
| iPhone and iPad | `Platform/Apple.sh --simulator --demo` | `TEAM=… Platform/Apple.sh --iphone` |
| Android | `Platform/Android/build.sh --demo --install` | `Platform/Android/build.sh --install` |

## Before using it

- It is an experiment to learn from and to try Morphglass, **not an official app**. It is not affiliated with Spotify or
  Apple, nor endorsed by them, and all trademarks belong to their owners.
- It takes your own Spotify account, with Premium to play whole songs. It signs in on Spotify's own page, and the
  session stays on your device.
- It uses interfaces of Spotify that are not public, so it can stop working at any time, and using it may go against
  [Spotify's terms](https://www.spotify.com/legal/end-user-agreement/). That is up to you, and at your own risk.
- Songs are only decrypted by the DRM of each system, and nothing here breaks it. Stopify's engine can keep songs on
  disk, still encrypted; this app does not use that.

## Tests

`ninja -C .build/linux MusicTests && .build/linux/MusicTests` checks the colors taken from the covers, the picture of
the lock screen, the favorites and the playlists. `cargo test` in `Engine` and in `Engine/stopify` checks the engine.

## License

[MIT](LICENSE). What it takes from others, with their licenses, is in [Third-Party Notices](THIRD_PARTY_NOTICES.md).
