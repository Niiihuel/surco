<div align="center">

<img src="Resources/icon.png" width="112" alt="">

# Surco

**A music player with the look, the feel and the motion of Apple's, for the computer and the phone.**

**Made with [Morphglass](https://github.com/Niiihuel/Morphglass)**

[![Build](https://img.shields.io/github/actions/workflow/status/Niiihuel/surco/build.yml?branch=main&label=build)](https://github.com/Niiihuel/surco/actions/workflows/build.yml)
[![Version](https://img.shields.io/badge/version-0.0.5-0088ff)](CMakeLists.txt)
[![C++20](https://img.shields.io/badge/C%2B%2B-20-0088ff?logo=cplusplus&logoColor=white)](CMakeLists.txt)
[![Rust](https://img.shields.io/badge/engine-Rust-ff9500?logo=rust&logoColor=white)](Engine)
[![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20macOS%20%7C%20Windows%20%7C%20Android%20%7C%20iOS-6155f5)](#build)
[![MIT License](https://img.shields.io/github/license/Niiihuel/surco?color=34c759)](LICENSE)
[![Stars](https://img.shields.io/github/stars/Niiihuel/surco?style=flat&logo=github&color=ffcc00)](https://github.com/Niiihuel/surco/stargazers)

![The player and its queue on a computer, and the player on a phone](Documentation/Images/Surco.webp)

</div>

**Surco** plays music on **Linux, macOS, Windows, Android, iPhone and iPad**. Its whole interface is
[Morphglass](https://github.com/Niiihuel/Morphglass) in C++, the same everywhere, and each system only has a small host
in `Platform`.

- **Covers that melt into their own color**, in the pages, in the player and on the lock screen.
- **Lyrics that follow the voice**, syllable by syllable where their times are known, with the words that are held rising
  and shining, and their translation, by Google, which only gets the words once the
  translation is turned on.
- **A player that grows from its capsule**: only the cover flies, nothing is scaled, and a drag takes it back.
- **One search for everything**: artists, albums, songs and playlists together, or only one of them.
- **The music of Deezer, Spotify, Apple Music, Tidal or Qobuz**, with an account: their pages, their search and your
  library. Sign in once on each service's own page — no cookies files, no ARL strings, no wrapper setup in Settings. Each
  keeps its own session and its own audio quality choice.
- **The quality of the sound**, chosen in the settings for each service. The player shows the one that really came.
- **The video of a song behind its player**, where it has one: a stretch of the official one in YouTube, without its sound.
  The page of an artist opens with that of one of their songs, and takes its color. Where YouTube refuses it the picture
  stays. Not on a television, and the settings can leave only the pictures. A song of Apple Music on a phone held upright
  has the moving cover of its album instead, if Apple made one.
- **The music files of the device**, beside the service's or without any: no network or account.
- **Playlists** to make, edit, fill with suggestions, share and delete, beside the queue and the library.
- **The controls of each system**: the lock screen, the control panel, the Dynamic Island and the media keys.
- **New albums** of the artists in your library, told once and only while the app is open. It can be turned off.
- **Updates** to the next version from the app itself, on Linux, macOS, Windows and Android, which asks to
  allow it once.
- **English and Spanish**: the one of the system.

![What is new, on a computer](Documentation/Images/New.webp)

![Home, an artist, the player and the categories on a phone](Documentation/Images/Phone.webp)

The covers and the photos of these pictures belong to their owners.

This is Surco written again from nothing, and it counts its versions from 0.0.1. The one before it, up to 1.2.0, was
another app, and its library does not come over to this one.

## Download

[The last version](https://github.com/Niiihuel/surco/releases/latest) is there for each system:

- **Linux** (x86-64): unpack it and open `surco`. It takes a system as new as Arch, with SDL 3.4 and FFmpeg 9.
- **macOS** (Apple silicon): Apple has not notarized it, so the first time it is allowed in System Settings, Privacy &
  Security.
- **Windows** 10 or 11 (x86-64): open `Surco-Setup.exe`, which installs it for you alone. Nobody signed it, so the first
  time Windows warns: More info, Run anyway. It takes a graphics card with Vulkan, and Chrome or Edge for the songs. The
  `.zip` is what the app updates itself from, and also opens without being installed.
- **Android** 8 or later: open the APK on the phone and allow it to be installed. The one of `arm64` is for phones, and that of
  `arm32` for the televisions that only run 32 bits.
- **iPhone and iPad**: in TestFlight, for its testers only for now.

## Build

Morphglass comes from GitHub, at the commit in `cmake/Morphglass.commit`. To try a checkout of it, `MORPHGLASS` says
where it is, or `-DMUSIC_MORPHGLASS=…` where CMake is called directly. It takes CMake, Ninja, Python and a C++20
compiler. On Linux it also takes SDL 3.4 and FFmpeg 7.1 or later, which the built app needs too, of the same major
version.

The engine in `Engine` is written in Rust (`surco-core` in `Engine/core`, originally derived from
[Stopify](https://github.com/myself-tsuki/Stopify)). Playback of local files, downloads and native service audio runs on the
engine's own audio output without a permanent browser; a browser is opened for sign-in and where native playback is not
available. The demo does without it, with songs, covers and words that are made up: no network, account or sound.

| System | Demo | With the engine |
|---|---|---|
| Linux | `cmake -G Ninja -B .build/linux -DCMAKE_BUILD_TYPE=Release -DMUSIC_DEMO=ON && ninja -C .build/linux MusicDemo` | the same without `-DMUSIC_DEMO=ON`, and `Music` |
| macOS | `Platform/Apple.sh --demo` | `Platform/Apple.sh` |
| Windows | as Linux, from the terminal of Visual Studio, with what `.github/actions/windows` installs | the same, and `Music` |
| iPhone and iPad | `Platform/Apple.sh --simulator --demo` | `TEAM=… Platform/Apple.sh --iphone` |
| Android | `Platform/Android/build.sh --demo --install` | `Platform/Android/build.sh --install` |

## Before using it

- It is an experiment to learn from and to try Morphglass, **not an official app**. It is not affiliated with Deezer,
  Spotify, Tidal, Qobuz, YouTube, Google or Apple, nor endorsed by them, and all trademarks belong to their owners.
- It takes your own account of one of the five services, with whatever subscription that account has — nothing bypasses a
  service's subscription or download entitlement. Signing in is the only step. On a computer that page opens in a browser
  window and closes by itself once the login is read (Tidal uses OAuth PKCE; Qobuz's session token and app id are read from
  its web session). On a phone Deezer opens in the phone's browser, and the other four in an in-app web view. Tidal and Qobuz
  play FLAC natively in the app; Deezer, Spotify and Apple Music play in their web players (Apple Music also on phones).
- Songs of Deezer play in Deezer's web player, in a hidden Chromium, Chrome or Edge window on a computer and in the system's web
  view on a phone. Your account determines how much of each song plays. Without one, previews last thirty seconds.
  The settings ask for up to MP3 at 128 or 320 kbit/s, which is the first choice, or for the best there is, up to FLAC.
  What your account or the song does not have goes down to the next one. What you chose at deezer.com no longer counts.
- Songs of Spotify play in the same hidden browser, with a player of Surco's own, and only with an account. The browser's own
  DRM opens them, Widevine or FairPlay, and nothing here breaks it: Chromium on Linux takes it from the one that is
  installed, which has to have been opened once. They sound in AAC at 256 kbit/s with Premium, the most of Spotify's own web
  player, and at 128 without it or if the settings say so. Surco does not tell Spotify what was
  played, nor shows among its devices. A free account would hear no ads, which Spotify may take badly.
- Surco filters audio ads in Deezer's player. If a break was already queued, Surco tries to mute it and return to the song.
  The filter depends on Deezer's web player and may stop working if it changes.
- What works without a connection:

  | | Without a connection |
  | --- | --- |
  | Your own files, in **Local Music** | Yes, without an account too |
  | A song of Deezer or Spotify that matches one of your files | Yes, from your own file, marked **Local File** |
  | Search, and the pages of albums, artists and playlists of the service | No |

  A match needs the same title, artist and album, almost the same length, and a file that has not changed since it was added.

  In **Local Music**, use **Import Files…** or **Add Folder…** to add your recordings. To import a UTF-8
  `.m3u` or `.m3u8` playlist, add the folder with its audio files or select them together. Surco keeps the order and
  repeated songs. It skips links, streams and paths outside the files you imported.

  Before unplugging a removable drive, choose **Copy to This Device** from the menu of a local song, album or playlist.
  On a catalog album, playlist or the **Songs** page with local matches, choose **… → Save Local Playlist**.
  The notice shows how many entries had a matching file. Open **Local Music → Playlists** to play the saved list
  offline. Saving again updates it and reuses the copies. Removing a playlist leaves its songs in the library.
  Surco leaves the original files on your drive untouched.

- It uses interfaces of Deezer, of Spotify and of YouTube that are not public, so it can stop working at any time, and using
  it may go against [Deezer's terms](https://www.deezer.com/legal/cgu),
  [Spotify's](https://www.spotify.com/legal/end-user-agreement/) or [YouTube's](https://www.youtube.com/t/terms), and cost
  you the account. That is up to you, and at your own risk.

## Tests

`ninja -C .build/linux MusicTests && .build/linux/MusicTests` checks the colors taken from the covers, the picture of
the lock screen, the favorites, the playlists, the links and the settings. In `Engine`, run `cargo test --workspace --locked`
for the engine and `node --test Engine/core/tests/*.test.mjs` for what runs in the hidden page. The latter uses Node.js with no
extra packages, account or network connection.

## Support

If you like Surco, a star helps others find it.

## Star history

<a href="https://www.star-history.com/?repos=Niiihuel%2Fsurco&type=date&legend=top-left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=Niiihuel%2Fsurco&type=date&legend=top-left&theme=dark">
    <img alt="Surco's stars over time" src="https://api.star-history.com/chart?repos=Niiihuel%2Fsurco&type=date&legend=top-left" width="640">
  </picture>
</a>

## License

[MIT](LICENSE). What it takes from others, with their licenses, is in [Third-Party Notices](THIRD_PARTY_NOTICES.md).
