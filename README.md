# Surco

A native music player for the desktop, written entirely in Rust. The desktop interface is
built with [GPUI](https://www.gpui.rs/) (`gpui-kit` / `gpui-component`); there is no web view.
*Surco* is the groove of a record: where the needle travels.

![The home page: mixes and picks made from what is played](docs/screenshots/home.jpg)

It plays without an account. What is liked, kept and listed stays on the machine that
plays it; a playlist is shared as a link that carries it whole.

## What it does

- Search as you type, artist and album pages, and a home page that grows with what is
  played: mixes of the artists played most, a card for the time of day, what is played
  again and again, picks for fans of an artist and news from the ones followed.
- Gapless playback with crossfade, a ten-band equaliser, even loudness and a choice of
  output device and quality.
- Synced lyrics, the song's own video beside it or over the whole window, the queue,
  shuffle with the catalog's picks woven in.
- A library that searches, sorts, pins and lists as lines, rows or tiles; local
  playlists, likes and downloads for listening without a network.
- Import public Spotify, YouTube Music and Apple Music playlists or albums by pasting
  their links in the search bar, or from the library and settings. Export a playlist
  as artist-and-title text to paste into a playlist transfer service. Spotify imports
  read the whole playlist; songs that cannot be matched are reported after the import.
- A bell for what the artists followed release, and for later versions of the app.
- A local profile with a picture of its own, cropped as it is picked and washing the page in
  its colour, and the account moved to a phone, a TV or another computer on the same
  network, either way: a camera reads its QR, or its twelve-character code is typed.

| | |
|---|---|
| ![What plays, its video tall at the top of the right panel](docs/screenshots/playing.jpg) | ![Synced lyrics with their translation](docs/screenshots/lyrics.jpg) |
| ![A playlist and a song's menu](docs/screenshots/playlist.jpg) | ![Search results as they are typed](docs/screenshots/search.jpg) |
| ![The local profile](docs/screenshots/profile.jpg) | ![Moving the account to another device](docs/screenshots/handoff.jpg) |

## Mobile

Mobile (iOS and Android) is being rebuilt as native apps over the UI-agnostic `surco-engine`
crate via FFI (Phase 2). Desktop GPUI is the active target in this workspace.

## Crates

| Crate | What it is |
|---|---|
| `crates/app` | Native GPUI desktop interface: host bridge, theme, pages, lyrics, video surface, cinema and dialogs. |
| `crates/engine` | UI-agnostic orchestration: playback state machine, backend worker, offline library, sync, i18n, video frame scheduling and atomic file storage. |
| `crates/core` | `Track`, the play queue, lyrics and the picks of the home page. No I/O. |
| `crates/youtube` | YouTube Music as a catalog and as a source of audio and video streams. |
| `crates/audio` | Decode, two-deck output with gapless and crossfade, equaliser. |
| `crates/video` | Reads a fragmented MP4 and decodes its H.264 pictures. |

## Build

```sh
cargo run -p surco
cargo test --workspace
```

On NixOS, through the shell that brings the system libraries:

```sh
nix-shell shell.nix --run "cargo run -p surco"
```

On other Linux systems the build needs the development packages of ALSA, fontconfig,
libxkbcommon, Wayland and XCB.

## Releases

A tag `v1.2.3` that matches the version in `Cargo.toml` builds Linux, Windows, macOS and
Android and publishes them together. A running app finds the release, fetches the program of its
system, checks it against the release's sums and puts it in its own place; the user
restarts when they choose. On Android the package is handed to the system's installer
([signing](docs/android.md#updates)). `minimum` in `Cargo.toml` is the oldest version that may keep
running: a build older than the minimum of the latest release has to take it in before
it goes on.

## License

Surco is free software under the [GNU General Public License](LICENSE), version 3 or
later.

`crates/audio` is adapted from [noFAYZ/zuno](https://github.com/noFAYZ/zuno)
(Apache-2.0, see `LICENSES/Apache-2.0.txt`); each adapted file names its origin and what
changed. The desktop interface uses GPUI (`gpui-kit` / `gpui-component`). The icons under `crates/app/assets/icons` are from Lucide (ISC, see
`LICENSES/ISC-lucide.txt`). The interface is set in
[Figtree](https://github.com/erikdkennedy/figtree) (SIL Open Font License 1.1, see
`LICENSES/OFL-1.1-figtree.txt`), and Replay's headlines in
[Dela Gothic One](https://github.com/syakuzen/DelaGothic) (SIL Open Font License 1.1, its Latin
letters only, see `LICENSES/OFL-1.1-dela-gothic-one.txt`), the fonts under
`crates/app/assets/fonts`.

The import illustration uses service icons from [Simple Icons](https://simpleicons.org)
([CC0](https://github.com/simple-icons/simple-icons/blob/develop/LICENSE.md)). The
Spotify, YouTube Music and Apple Music marks identify supported sources and belong to
their respective owners. Surco is an independent project and is not affiliated with
these services.
