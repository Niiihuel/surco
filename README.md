# Morphglass Music

A music player made with [Morphglass](https://github.com/Niiihuel/Morphglass), to see the kit at work in a real app
on Linux, macOS, Android, iPhone and iPad. All of its interface is C++ and is the same everywhere; each system only
has a small host in `Platform`. Windows waits for the kit's text and pictures there.

- Covers that melt into their own color, in the pages, in the player and on the lock screen.
- Lyrics that follow the voice, word by word.
- The queue, the devices of the account, the library, the search and the playlists.
- The controls of each system: the lock screen, the control panel, the Dynamic Island and the media keys.

## Build

Morphglass comes from a checkout beside this one (`../UIKit-components`, or where `MORPHGLASS` says), or else from
GitHub. It takes CMake, Ninja, Python and a C++20 compiler.

The engine in `Engine` is written in Rust and needs `stopify-engine`, **which is not public yet**. Without it there is
the demo, with songs, covers and words that are made up: no network, account or sound.

| System | Demo | With the engine |
|---|---|---|
| Linux | `cmake -G Ninja -B .build/linux -DCMAKE_BUILD_TYPE=Release -DMUSIC_DEMO=ON && ninja -C .build/linux MusicDemo` | the same without `-DMUSIC_DEMO=ON`, and `Music` |
| macOS | `Platform/Apple.sh --demo` | `Platform/Apple.sh` |
| iPhone and iPad | `Platform/Apple.sh --simulator --demo` | `TEAM=… Platform/Apple.sh --iphone` |
| Android | `Platform/Android/build.sh --demo --install` | `Platform/Android/build.sh --install` |

Songs are only decrypted by the DRM of each system, and playing them takes a Spotify account. This project belongs to
neither Spotify nor Apple.

## Tests

`ninja -C .build/linux MusicTests && .build/linux/MusicTests` checks the colors taken from the covers and the picture
of the lock screen. `cargo test` in `Engine` checks the engine's side.
