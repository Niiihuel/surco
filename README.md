<div align="center">

<img src="crates/app/assets/icon-rounded.png" width="112" height="112" alt="Surco" />

# Surco

**A native, privacy-first music player for desktop and mobile — written 100% in Rust with GPUI.**

*Surco* is the groove of a record: where the needle travels.

<p>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.95%2B-000000?style=for-the-badge&logo=rust&logoColor=white" alt="Rust" /></a>
  <a href="https://www.gpui.rs/"><img src="https://img.shields.io/badge/Framework-GPUI%20%2B%20gpui--mobile-1DB954?style=for-the-badge" alt="GPUI + gpui-mobile" /></a>
  <a href="https://github.com/Niiihuel/surco/releases/latest"><img src="https://img.shields.io/github/v/release/Niiihuel/surco?style=for-the-badge&label=Release&color=1DB954" alt="Latest Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-2F81F7?style=for-the-badge" alt="GPL-3.0 License" /></a>
  <a href="https://github.com/sponsors/Niiihuel"><img src="https://img.shields.io/badge/Sponsor-Donate-EA4AAA?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="Sponsor on GitHub" /></a>
</p>

<p>
  <img src="https://img.shields.io/badge/Linux-x86__64-24292F?style=flat-square&logo=linux&logoColor=white" alt="Linux" />
  <img src="https://img.shields.io/badge/Windows-x86__64-24292F?style=flat-square&logo=windows&logoColor=white" alt="Windows" />
  <img src="https://img.shields.io/badge/macOS-Apple%20Silicon-24292F?style=flat-square&logo=apple&logoColor=white" alt="macOS" />
  <img src="https://img.shields.io/badge/Android-ARM64-24292F?style=flat-square&logo=android&logoColor=3DDC84" alt="Android" />
  <img src="https://img.shields.io/badge/iOS-iPhone-24292F?style=flat-square&logo=ios&logoColor=white" alt="iOS" />
</p>

<p>
  <a href="#screenshots">Screenshots</a> ·
  <a href="#features">Features</a> ·
  <a href="#download">Download</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="#support">Support</a>
</p>

</div>

---

Surco delivers a fast, GPU-rendered listening experience across **Linux, Windows, macOS, Android, and iOS** using [GPUI](https://www.gpui.rs/) (`gpui-kit` on desktop and `gpui-mobile` on phones) — **no Electron, no WebView**.

It plays **without an account**. Everything you like, follow, download, and organize stays locally on your device, and you can move your library between devices over your local network whenever you want.

---

## Screenshots

### Desktop (Linux · Windows · macOS)

![Surco Desktop — Library, Home mixes, Now Playing and Lyrics preview](assets/screenshots/desktop-home.jpg)

### Mobile (Android · iOS)

<div align="center">
<table>
  <tr>
    <td align="center">
      <img src="assets/screenshots/mobile-home.jpg" width="210" alt="Mobile Home" /><br />
      <sub><b>Home &amp; Personalized Mixes</b></sub>
    </td>
    <td align="center">
      <img src="assets/screenshots/mobile-player.jpg" width="210" alt="Mobile Now Playing" /><br />
      <sub><b>Now Playing &amp; Live Lyrics</b></sub>
    </td>
    <td align="center">
      <img src="assets/screenshots/mobile-video-lyrics.jpg" width="210" alt="Mobile Canvas Video" /><br />
      <sub><b>Canvas Video &amp; Lyrics</b></sub>
    </td>
    <td align="center">
      <img src="assets/screenshots/mobile-playlist.jpg" width="210" alt="Mobile Playlist" /><br />
      <sub><b>Playlists &amp; Color Wash</b></sub>
    </td>
  </tr>
</table>
</div>

<details>
<summary><b>More screenshots — Your Replay &amp; Listening Insights</b></summary>
<br />
<div align="center">
  <img src="assets/screenshots/mobile-replay.jpg" width="240" alt="Your Replay on mobile" />
</div>
</details>

---

## Features

### Playback & Audio Engine
- **Two-deck gapless engine** with smooth crossfade, loudness normalization, mono mixdown, and silence skipping.
- **10-band equaliser**, selectable output device, and streaming quality controls.
- **SponsorBlock integration** to automatically skip non-music segments, intros, outros, and promos in music videos.
- **Native system integration**: OS media keys, lock-screen / notification controls, and background playback on Android & iOS.

### Lyrics & Music Videos
- **Synced line- and word-by-word lyrics** with built-in translation and smooth GPU glide animations.
- **Embedded music videos** decoded natively (fragmented MP4 / H.264) in the Now Playing panel, mobile canvas player, and full-window Cinema mode.

### Discovery, Search & Library
- **Search as you type** across songs, artists, albums, playlists, and videos.
- **Living Home feed** generated locally from your listening habits: top-artist mixes, time-of-day cards, on-repeat picks, fan recommendations, and a release bell for followed artists.
- **Full local library**: sortable/resizable playlist tables, folders, pins, likes, compact/grid views, and **offline downloads**.
- **Cross-service import & export**: paste any public **Spotify**, **YouTube Music**, or **Apple Music** playlist/album link to import it completely, or export playlists as clean text.

### Your Replay (Wrapped)
- Local listening statistics across **This month**, **This year**, and **All time**: minutes listened, top tracks & artists, 24-hour listening area chart, listening streaks, busiest day, and on-repeat highlights.
- **Instagram Stories–style Wrapped viewer**: full-screen animated slides with segmented auto-advancing progress bars, tap left/right navigation, press-and-hold to pause, swipe gestures, and GPU-painted op-art graphics.

### Social, Recognition & Multi-Device
- **Together (Listening Rooms)**: create or join synchronized listening rooms using a short room code so everyone hears the same track in lockstep.
- **Song Recognition**: identify music playing around you directly via your microphone.
- **Local Network Handoff**: move your profile, playlists, likes, and history between PC, Android, and iOS over LAN by scanning a QR code or entering a 12-character code.
- **Scrobbling**: optional Last.fm and ListenBrainz scrobbling with credentials kept strictly on-device.

---

## Download

Prebuilt binaries and packages are published automatically on [**GitHub Releases**](https://github.com/Niiihuel/surco/releases/latest):

| Platform | Artifact |
|---|---|
| **Linux** (`x86_64`) | `surco-<version>-linux-x86_64.tar.gz` |
| **Windows** (`x86_64`) | `surco-<version>-windows-x86_64.zip` |
| **macOS** (`arm64`) | `surco-<version>-macos-arm64.tar.gz` |
| **Android** (`arm64-v8a`) | `surco-<version>-android-arm64.apk` (signed) |
| **iOS** (`arm64`) | Distributed via TestFlight (built from `ios/` + `scripts/testflight.py`) |

Desktop and Android releases include SHA-256 verification (`SHA256SUMS`) and built-in in-app update notifications.

---

## Architecture

| Crate / Folder | Responsibility |
|---|---|
| `crates/app` | Shared GPUI interface for desktop and mobile: shell, theme, pages, lyrics, video surface, cinema, dialogs, and Replay Stories. |
| `crates/mobile` | Native Android (`android-activity`) & iOS (`gpui-mobile`) entry crate linking `surco_app` with platform media, audio, and system bridges. |
| `crates/engine` | UI-agnostic orchestration: playback state machine, backend workers, offline storage, Together rooms, Replay stats, scrobbling, SponsorBlock, and i18n. |
| `crates/core` | Pure domain types (`Track`, queue, lyrics, home recommendations) with zero I/O. |
| `crates/youtube` | YouTube Music catalog, search, and audio/video stream resolver. |
| `crates/audio` | Native decoder, two-deck gapless/crossfade output, and 10-band equaliser. |
| `crates/video` | Fragmented MP4 demuxer and H.264 frame decoder. |
| `android/` | Android Gradle project, adaptive launcher icons, media session, and JNI bridges. |
| `ios/` | XcodeGen project (`project.yml`), native `MPNowPlayingInfoCenter` / `AVAudioSession` bridge, and App Store assets. |

---

## Build from Source

### Prerequisites
- **Rust** `1.95+` (stable toolchain)
- **Linux system libraries**:
  ```sh
  sudo apt-get install libasound2-dev libxkbcommon-dev libxkbcommon-x11-dev \
    libwayland-dev libfontconfig1-dev libxcb-shape0-dev libxcb-xfixes0-dev pkg-config
  ```

### Desktop
```sh
cargo run -p surco
cargo test --workspace
```

### Android
Requires Android SDK, NDK, Java 17, and `cargo-ndk`:
```sh
# Build, install, and launch on the running x86_64 emulator
./scripts/android.sh

# Build release APK for ARM64 phones
./scripts/android.sh --release --arm --no-run
```

### iOS (macOS + Xcode)
Requires Xcode, `xcodegen`, `cmake`, `ninja`, and `aarch64-apple-ios` Rust target:
```sh
python3 scripts/build-ios.py
```

---

## Support

Surco is free, open-source software with no ads, no tracking, and no accounts. If you enjoy using it and want to support ongoing development across desktop, Android, and iOS, you can sponsor the project on GitHub:

<a href="https://github.com/sponsors/Niiihuel">
  <img src="https://img.shields.io/badge/Sponsor%20Niiihuel-GitHub%20Sponsors-EA4AAA?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="Sponsor Niiihuel on GitHub" />
</a>

---

## License & Acknowledgments

Surco is free software licensed under the [GNU General Public License v3.0 or later](LICENSE).

- `crates/audio` is adapted from [noFAYZ/zuno](https://github.com/noFAYZ/zuno) (Apache-2.0, see [LICENSES/Apache-2.0.txt](LICENSES/Apache-2.0.txt)).
- Built with [GPUI](https://www.gpui.rs/), `gpui-kit`, and `gpui-mobile`.
- Icons under `crates/app/assets/icons` include glyphs from [Lucide](https://lucide.dev/) (ISC, see [LICENSES/ISC-lucide.txt](LICENSES/ISC-lucide.txt)).
- Typography uses [Figtree](https://github.com/erikdkennedy/figtree) (OFL-1.1, see [LICENSES/OFL-1.1-figtree.txt](LICENSES/OFL-1.1-figtree.txt)) and [Dela Gothic One](https://github.com/syakuzen/DelaGothic) (OFL-1.1, see [LICENSES/OFL-1.1-dela-gothic-one.txt](LICENSES/OFL-1.1-dela-gothic-one.txt)).
- Service icons for playlist import are from [Simple Icons](https://simpleicons.org/) (CC0). Segment skip data is powered by [SponsorBlock](https://sponsor.ajay.app/) (CC BY-NC-SA 4.0).
- Spotify, YouTube Music, and Apple Music marks identify supported sources and belong to their respective owners. Surco is an independent project and is not affiliated with these services.
