# Spotify Encore reference assets

## Evidence and scope

REA's Chromium capture of `https://open.spotify.com/` (`ev_ccf05e3…`,
`/tmp/surco_spotify_rea/summary.json`) establishes **Web Player** provenance.
Response bodies were not retained in that capture. The associated scratch CSS,
font files, and JS are separate local reference artifacts. This is not an
extraction from the Spotify desktop client; the desktop walkthrough is a visual
reference only.

- **S1:** `web-player.3c8775f0.css` and `encore_tokens.txt` supply the Encore
  dark colors, spacing, corner radii, rem scales, overlay shadow and motion
  tokens in `theme.rs`. The bright accent is `#1ED760`. New spacing, typography,
  shadow, and easing tokens are available for subsequent UI slices; this task
  does not change each surface's layout or animations.
- **S2:** The web CSS references SpotifyMix WOFF2 faces on `encore.scdn.co`.
  The local GPUI files are converted SFNTs; `fc-scan` identified `Spotify Mix UI`
  (Regular/Bold) and `Spotify Mix UI Title` (Bold/Extrabold). Mono, variable and
  script-specific faces are not loaded in this slice. The exact glyph paths
  below match `encore~web-player.eadfdb20.js` via `encore_icons.json`.

| Candidate | Web module / shape | Decision |
| --- | --- | --- |
| `equalizer` | `49482`: five-bar waveform; audio/video-switch hints, no equalizer label | Keep Surco's slider-shaped equalizer |
| `connect-device` | `57694`: speaker with two drivers next to a smaller device; no Connect label | Keep Surco's built-in device icon |
| `external-link` | `93499`: diagonal arrow leaving a box; no corroborating DOM role | Shape match only; not wired |
| `queue-add` | `1901`: queue rows with a plus; no corroborating DOM role | Shape match only; not wired |

The web DOM corroborates Search (`10442`), Home filled (`46749`), Browse
(`1768`), Close (`42216`), carousel previous/next (`9898`/`74927`), and Create
(`39862`). Only those glyph roles are enabled for the local overlay. Matching a
path in a web bundle does not establish that it is used for the same desktop
control.

## Local auto-discovery & opt-in

By default, if a gitignored `.encore-assets/` directory exists in the workspace
root (or next to the executable), Surco loads Spotify Mix UI/Title fonts and all
valid monochrome path-only Spotify Encore SVGs from it (keeping Surco's slider
`equalizer.svg` on built-in). Otherwise Surco falls back seamlessly to Figtree,
Dela Gothic One, and its built-in SVGs.

Set `SURCO_ENCORE_ASSETS=/absolute/path/to/private/encore-assets` to point to a
different local directory, or `SURCO_ENCORE_ASSETS=""` to force the built-in
defaults even when `.encore-assets/` is present. No files are downloaded,
written, or packaged into Git.

Place only the files you want to try directly in that directory:

- `SpotifyMixUI-Regular.ttf` and `SpotifyMixUI-Bold.ttf` for UI text;
  `SpotifyMixUITitle-Bold.ttf` and `SpotifyMixUITitle-Extrabold.ttf` for display
  text. Each pair must be present; fonts are capped at 1 MiB each and a missing
  pair or registration error leaves that role on its built-in family.
- `browse.svg`, `chevron-left.svg`, `chevron-right.svg`, `close.svg`,
  `home-fill.svg`, `plus.svg`, and `search.svg`. The accepted extraction format
  is the 16×16 or 24×24 currentColor SVG wrapper containing only path data
  (`<path d="…"/>`); the reader caps files at 16 KiB. Missing files or rejected
  wrappers fall back to the built-in glyph. This is a format check, not a
  sanitizer or comprehensive path validator.

## Redistribution boundary

No redistribution license was established for the extracted fonts or SVGs;
public CDN availability is not permission to redistribute or convert them.
Only use copies you are entitled to use. Do not stage the extracted bytes,
include them in source/release archives, or share the private overlay directory.
The bundled glyph tree contains Surco's pre-extraction SVGs. Keep private
reference files in a separate directory outside the checkout; the runtime
looks for them only when the environment variable is set.
