<div align="center">

<img src="Resources/icon.png" width="112" alt="">

# Surco

**A music player with the look, the feel and the motion of Apple's, for the computer and the phone.**

**Made with [Morphglass](https://github.com/Niiihuel/Morphglass)**

[![Build](https://img.shields.io/github/actions/workflow/status/Niiihuel/surco/build.yml?branch=main&label=build)](https://github.com/Niiihuel/surco/actions/workflows/build.yml)
[![Version](https://img.shields.io/badge/version-0.0.2-0088ff)](CMakeLists.txt)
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
- **The music of Deezer or of Spotify**, with an account: their pages, their search and your library. The settings choose,
  and each keeps its own session.
- **Downloads** of songs, albums, playlists and liked songs, where the service allows them. They play without a connection.
- **The quality of the sound**, chosen in the settings for each service. The player shows the one that really came.
- **The video of a song behind its player**, where it has one: a stretch of the official one in YouTube, without its sound.
  The page of an artist opens with that of one of their songs, and takes its color. Where YouTube refuses it the picture
  stays. Not on a television, and the settings can leave only the pictures.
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
- **Windows** 10 or 11 (x86-64): unpack it and open `surco.exe`. Nobody signed it, so the first time Windows warns: More
  info, Run anyway. It takes a graphics card with Vulkan, and Chrome or Edge for the songs.
- **Android** 8 or later: open the APK on the phone and allow it to be installed. The one of `arm64` is for phones, and that of
  `arm32` for the televisions that only run 32 bits.
- **iPhone and iPad**: in TestFlight, for its testers only for now.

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
| Windows | as Linux, from the terminal of Visual Studio, with what `.github/actions/windows` installs | the same, and `Music` |
| iPhone and iPad | `Platform/Apple.sh --simulator --demo` | `TEAM=… Platform/Apple.sh --iphone` |
| Android | `Platform/Android/build.sh --demo --install` | `Platform/Android/build.sh --install` |

## Before using it

- It is an experiment to learn from and to try Morphglass, **not an official app**. It is not affiliated with Deezer,
  Spotify, YouTube, Google or Apple, nor endorsed by them, and all trademarks belong to their owners.
- It takes your own account of Deezer or of Spotify. It signs in on the service's own page, and the session stays on your
  device. On a computer that page opens in a browser of the app's own, which remembers you for the next time, Google account included,
  until you sign out in the app. On a phone Deezer's opens in the phone's browser, with the accounts it already has. That one
  still knows you after you sign out in the app: to use another account, sign out at deezer.com too. Spotify's opens
  inside the app there, only for an email and a password: Google and the others refuse to sign in like that.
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
- Choose **Download** from a song or collection and find it under **Library → Downloads**. What lands on the disk is the
  audio as the service itself keeps it, opened while it arrives, with its title, artist, album, place in the album, year,
  cover and lyrics written into the file. Deezer keeps MP3 at 320 or 128 kbit/s, or FLAC with Premium, and only when the
  web session allows downloads; Spotify keeps Ogg Vorbis at 320 kbit/s with Premium and 160 without it (lossless is asked
  for and not given yet). Each account has its own downloads. They come in the quality of the settings; after a
  change, the ones you have stay until you download them again, and the one that plays is the one that is here.
  Deezer's come the way [deezer-downloader](https://github.com/kmille/deezer-downloader) asks, Spotify's the way
  [zotify](https://github.com/Googolplexed0/zotify) asks librespot. They play with the player of the app itself, so a
  download needs no browser, no account and no connection, on a television or an iPhone as well.
  [Spotify's rules for developers](https://developer.spotify.com/policy) do not allow downloads of its content at all.
- What works without a connection:

  | | Without a connection |
  | --- | --- |
  | Your own files, in **Local Music** | Yes, without an account too |
  | A song of Deezer or Spotify that matches one of your files | Yes, from **Available Offline** in Downloads. It says **Local File** |
  | A download of Deezer or Spotify, from **Available Offline** | Yes |
  | Search, and the pages of albums, artists and playlists of the service | No |

  A match needs the same title, artist and album, almost the same length, and a file that has not changed since it was added.
- It uses interfaces of Deezer, of Spotify and of YouTube that are not public, so it can stop working at any time, and using
  it may go against [Deezer's terms](https://www.deezer.com/legal/cgu),
  [Spotify's](https://www.spotify.com/legal/end-user-agreement/) or [YouTube's](https://www.youtube.com/t/terms), and cost
  you the account. That is up to you, and at your own risk.

## Tests

`ninja -C .build/linux MusicTests && .build/linux/MusicTests` checks the colors taken from the covers, the picture of
the lock screen, the favorites, the playlists, the links and the settings. In `Engine`, run `cargo test --workspace --locked`
for the engine and `node --test stopify/tests/*.test.mjs` for what runs in the hidden page. The latter uses Node.js with no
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
