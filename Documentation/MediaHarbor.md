# MediaHarbor, compared — and what was taken from the comparison

Reviewed 2026-12-30 against <https://github.com/MediaHarbor/mediaharbor> (commit at the time of
writing). This note answers two questions about that project, sets them beside what Surco already
does, and records what was integrated from the comparison. **No code was taken from MediaHarbor.**
It is GPL-3.0-or-later; Surco is MIT. Copying its code — renamed or not — would make the copy a
derivative work under the GPL and would force Surco to be relicensed. Renaming files or identifiers
does not change that: the obligation follows the work, not its names. What could be taken cleanly
was the *feature list and the public protocol shapes*, and those were implemented here from their
own specifications (ISO/IEC 23001-7 for sample encryption, the public `.wvd` container layout).

## Do they do 256 kbps music?

Yes, in two different places:

- **Spotify playback and download: AAC up to 256 kbps.** MediaHarbor's own table says "AAC up to
  256 kbps" (`README.MD`, Supported services), its quality list offers `aac-high` (256) and
  `aac-medium` (128) only (`src/core/src/services/spotify/native_engine.rs:33`), and its
  "Known limitations" repeats that Spotify downloads are AAC only, up to 256 kbps. Those files come
  from the `file_ids_mp4` manifest (formats 11 = 256, 10 = 128) behind Widevine, so they need the
  user's own `.wvd` device file plus a Spotify sign-in — MediaHarbor ships no `.wvd`
  (`src/core/src/services/spotify/session.rs:2482`, `src/types/settings.ts:155`).
- **Apple Music: AAC 256 kbps too** (stereo, binaural and downmix renderings), with ALAC only
  through an external wrapper daemon the user runs.

## Can songs be downloaded from Spotify there?

Yes. The native Spotify downloader accepts track, album and playlist links (podcasts, videos,
audiobooks and artist links are refused), deduplicates against the library, tags the files, and
skips tracks already downloaded from the same service at the same quality.

## What Surco already does in this area

| | MediaHarbor | Surco (this checkout) |
| --- | --- | --- |
| Spotify playback quality | AAC 256 kbps (Premium) | AAC 256 kbps (Premium), AAC 128 otherwise — the web player's own formats, opened by the browser's DRM (`Engine/stopify/src/spotify/mod.rs:49`, `Source/Settings.cpp:235`) |
| Spotify downloads | AAC 256/128 file, needs `.wvd` | Ogg Vorbis 320 kbps (Premium) / 160 (free) file, needs no `.wvd`: librespot asks for the song and its key the way a player does (`Engine/stopify/src/spotify/libre.rs:27`) |
| Download quality choice | Per service, native qualities only | Per service in Settings; counts for downloads from the next song |
| Other services | Tidal, Qobuz, Deezer, YouTube, YouTube Music, radio, yt-dlp links | Deezer (MP3 320/128, FLAC), Apple Music in progress, local files |

So the 256 kbps question was already answered for playback, and a Spotify download already existed —
in a higher bitrate, but as Ogg Vorbis from the desktop client rather than AAC from the web
playground. The one thing MediaHarbor has that Surco does not is the **AAC file** path: downloading
the `file_ids_mp4` file and opening its samples with a Widevine license obtained with the user's
own `.wvd`. That path matters when Spotify refuses the desktop audio key
(`libre.rs:234`, "Spotify refused the key that opens this song for download"), which is exactly the
failure the AAC route exists to step around.

## What was integrated from this review

Written here, from the specifications, with no MediaHarbor code read beyond its README, its
quality lists and its file names:

- `Engine/stopify/src/spotify/mp4.rs` — CENC sample decryption (ISO/IEC 23001-7): finds a track's
  `tenc` (key id, scheme, IV size or constant IV), reads `senc` in the sample table or in each
  fragment, and opens the protected stretches of each sample in counter mode. `cbcs` is refused by
  name rather than decrypted wrongly. Also extracts a Widevine `pssh` box. Covered by synthetic
  unit tests (plain and fragmented layouts, wrong key, unprotected passthrough).
- `Engine/stopify/src/spotify/widevine.rs` — the `.wvd` container parser (versions 1 and 2) and
  protobuf field framing. The device key it carries is never logged.
- `spotify_wvd` in the saved state (`Engine/stopify/src/store.rs`), with `spotify_wvd()` /
  `set_spotify_wvd()` on the engine (`Engine/stopify/src/service.rs`), mirroring the existing
  Apple wrapper setting. Empty by default; nothing is bundled.

## AAC downloads: implemented, awaiting a live device

The three steps that were open are now in, on the same terms — the protocol facts (seek table,
challenge fields, license derivation), the code ours:

1. **License exchange** — `widevine.rs` now builds the signed request (PSS/SHA-1 over the request,
   Android request ids as hexadecimal text), posts it to
   `{AUDIO}/widevine-license/v1/audio/license` with the web session's own headers, and opens the
   answer: session key RSA-decrypted with the device key, encryption/authentication keys derived
   with CMAC over `ENCRYPTION`/`AUTHENTICATION` contexts bound to the request, signature checked
   with HMAC-SHA256, content keys AES-CBC decrypted. CMAC (RFC 4493) and HMAC (RFC 4231) are
   checked against their published vectors, and a challenge/answer round trip is tested against a
   generated device. RSA comes from the `rsa` crate (MIT/Apache-2.0); nothing from MediaHarbor's
   GPL code.
2. **Download wiring** — in `libre.rs`, when Spotify refuses the desktop audio key and a `.wvd` is
   configured, the download falls back to `Spotify::download_aac` (`mod.rs`): the `file_ids_mp4`
   file at the quality asked for (256 with Premium, 128 otherwise), its `pssh` from Spotify's seek
   table, the license above, and `mp4::decrypt_mp4` over the whole file. `downloads.rs` gained a
   plain-bytes body beside the streamed one and keeps the result as `audio.m4a`, tagged like every
   other download, playable offline. Without a `.wvd` the refusal is reported as it was.
3. **Settings** — a "Widevine Device (.wvd)" path field under Spotify's Downloads section
   (`Source/Settings.cpp`), through `musicSpotifyWvd`/`MusicActionSetSpotifyWvd`, mirroring the
   Apple wrapper host. The desktop build links with it; the demo engine has the matching stub.

What is **not** claimed: the exchange has not yet been run against Spotify's live endpoint with a
real device file and a Premium account — there is none in the test environment — so the first real
download is also the first live test. The `cbcs` scheme (the iPhone formats) is still refused by
`mp4.rs`; the desktop `cenc` files are the ones this path opens. If Spotify refuses the license
request itself, that error is what the download reports, and the librespot Ogg download remains
the way it was before this change.


## Apple Music: the same CDM, another license endpoint

Surco's Apple downloads before this pass went only through the wrapper daemon (`apple/wrapper.rs`,
`apple/decrypt.rs`): FairPlay templates from a running wrapper-lite, rip via Temari. Without that
daemon up and logged in, there was no download at all — the "still cannot get it" state.

MediaHarbor splits Apple Music in two: AAC renditions carry a Widevine key beside the FairPlay one
and are licensed natively, while ALAC is FairPlay-only and still needs the wrapper. Surco now does
the same split, reusing the CDM built for Spotify:

- `spotify/mp4.rs` learned CBCS (the pattern mode Apple's files use: CBC over the blocks the
  `tenc` pattern opens, clear blocks between, partial tail in counter mode), beside the CENC it
  already had. Tested with synthetic CBCS files.
- `apple/widevine_dl.rs` is the native AAC path: catalog `enhancedHls` → the stereo AAC rendition
  → init segment and byte ranges from the media playlist → the Widevine `pssh` from the playlist's
  key URI (the `…/s1/e1` preview key excluded) or from the init segment → a license request to
  `acquireWebPlaybackLicense` (JSON, `com.widevine.alpha`, the stored `media-user-token` as cookie,
  the scraped web token as bearer, one re-scrape on a 401/403) → segments fetched with the same
  headers → the assembled file opened with `mp4::decrypt_mp4`.
- `apple/download.rs` tries that path first for AAC quality, and falls back to it when the wrapper
  is unavailable for a higher quality; ALAC still goes through the wrapper as before. (Later updated:
  AAC and High both try Widevine AAC first; only Lossless tries a local wrapper first.)

On "without premium": neither MediaHarbor nor this path bypasses entitlement. Both sign in with the
user's own `media-user-token`; both surface Apple's refusal when the account is not entitled
(MediaHarbor maps the WebPlayback dialog to an auth error, and blames an inactive subscription
when a playable track yields no stream). Whether Apple grants a Widevine license to a non-subscriber
account is the server's decision, not the client's — for Spotify the free account still gets
128 kbps AAC; for Apple Music there is no equivalent free tier in this flow, only the preview key
every rendition carries, which this code deliberately never uses. If the license is refused, the
error says so, and nothing is kept.


## 2026-12-30 — Login-only five-service pass

Goal: the user picks a service and signs in once, with no cookies.txt export, no manual ARL or token
fields, no `.wvd` path field and no wrapper-host field in Settings. All of this runs locally in Surco
and is free; each service still enforces the signed-in account's own subscription (Premium for Spotify
320 kbps/256 AAC, HiFi/HiFi Plus for Tidal FLAC/hi-res FLAC, Studio/Sublime for Qobuz hi-res FLAC,
HiFi for Deezer FLAC, an active subscription for Apple Music). Nothing here bypasses paywalls.

### What the MediaHarbor engine does (architecture review, no GPL code copied)

- Two crates: `mediaharbor-core` (Rust services, CDM, downloads, SQLite, axum localhost streaming
  server, Symphonia+cpal native player) and a thin Tauri shell that emits events and owns login webviews.
- The native player never talks to a service directly: `PlaybackProvider` resolves a stream and
  registers it on a localhost axum server (`Bytes`, `Proxied`, `SeekableDeezer`, `AppleSeekable`,
  `TidalRemux`, `TempFile`); `NativePlayer` reads `http://127.0.0.1/...` with Symphonia `MediaSource`
  range reads and decodes locally.
- Its "Login with Spotify" is not OAuth: it re-reads `sp_dc` from a Netscape `cookies.txt` file and
  mints a web-player token via TOTP `/api/token`. Playback and Spotify AAC downloads go through a
  user-supplied `.wvd` (no CDM provisioning exists in MediaHarbor) + Widevine license + ffmpeg
  `-decryption_key` to ADTS. Apple AAC/Atmos likewise use `.wvd` + `acquireWebPlaybackLicense`; only
  Apple ALAC uses wrapper-v2 (HTTP control + `WV2D` TCP sample-decrypt socket on port 10020).
- Tidal uses PKCE OAuth (`6BDSRdpK9hqEBTgU` Android client, redirect
  `https://tidal.com/android/login/auth`) and `playbackinfopostpaywall` FLAC manifests (DASH clear FLAC
  or legacy AES-CTR `keyId`), with no Widevine and no wrapper. Refresh tokens are refreshed with Basic
  client `lw3vR6GE1vtNBsjv`.
- Qobuz has no DRM on FLAC: in-app webview capture hooks `/user/login` responses for `user.id` and
  `user_auth_token` and captures `X-App-Id` from request headers (token only works with the `app_id`
  that minted it). Signing secret comes from public `bundle.js` seeds/timezone buckets verified by
  probing `track/getFileUrl`. URLs come from MD5-signed `track/getFileUrl` (`format_id` 27/7/6 FLAC,
  5 MP3 320). Qobuz has no lyrics endpoint (community fallback).
- Deezer needs only the `arl` cookie from a web login: `deezer.getUserData` yields `sid`, `checkForm`
  and `license_token`; `media.deezer.com/v1/get_url` gives FLAC/MP3 URLs decrypted with Blowfish-CBC
  over the first 2048 of every 6144 bytes.

### What Surco now does (implemented here, MIT)

- **Five services** in `Service` (`Deezer`, `Spotify`, `AppleMusic`, `Tidal`, `Qobuz`), Settings and
  Welcome selectors, separate `Account` and default `Quality` per service (`tidal` and `qobuz` default
  to `Lossless`, `apple` to `Standard` AAC). Apple `music-user-token` is captured by webview on phones
  too (previously desktop-only), and phone `Sound` bridges set the right cookie per site and allow
  Widevine EME for `music.apple.com` on Android.
- **Tidal** (`Engine/stopify/src/tidal/`): PKCE login (`web_login_url` + verifier in `Shared` for phone
  webviews; Chromium session/history code scan + direct token exchange on desktop), auto-refresh with
  rotated refresh-token persistence via `session_snapshot`, v1 catalog/library/playlists, downloads
  from `playbackinfopostpaywall` with tier fallback: DASH FLAC remuxed to native `.flac` in pure Rust
  (`tidal/mp4.rs`, reading `dfLa` STREAMINFO + `mdat` samples — no ffmpeg dependency), legacy JSON
  AES-256-CBC key unwrap + AES-128-CTR (`Ctr64BE`) decryption, clear FLAC/MP3/AAC direct URLs. Lyrics
  from Tidal `/lyrics` (`subtitles` LRC or plain). Search also works signed out via client credentials.
- **Qobuz** (`Engine/stopify/src/qobuz.rs`): webview capture of `{user_id, user_auth_token, app_id}`
  (iOS fetch/XHR hook via script message handler; Android XHR/fetch hook + `X-App-Id` capture from
  `shouldInterceptRequest` headers; desktop Chromium profile headless CDP `Network` capture). Secret
  extracted and verified from live `bundle.js` and cached in `Session.secret` inside `Account.login`.
  FLAC (27→7→6), MP3 320 (5) downloads with MD5-signed `track/getFileUrl`, catalog/library/playlist
  calls, LRCLIB lyrics (`/api/get`) plus LyricsPlus. Catalog/search also work signed out with public app id.
- **Spotify without `.wvd`:** playback stays in the browser's own Widevine/FairPlay EME (AAC 256/128);
  downloads stay librespot Ogg Vorbis (320/160/96). `spotify/oauth.rs` now mints the desktop OAuth token
  silently from the existing `sp_dc` cookie (`/authorize` non-redirecting GET → 302 code exchange on
  loopback, any port fallback) and only opens a browser window if Spotify does not auto-approve. `.wvd`
  AAC fallback is no longer configured in Settings: it auto-uses a saved path, `~/.wvd` or
  `<data_dir>/device.wvd` if present.
- **Deezer:** unchanged Blowfish local downloads and web playback — already login-only (browser login
  captures `arl` automatically).
- **Apple Music:** native TTML lyrics implemented (`apple/api.rs` `lyrics_ttml` on `syllable-lyrics`
  with `/lyrics` fallback, parsed to line-synced `Lyrics` in `apple/catalog.rs`), racing LyricsPlus as
  before. Playback via MusicKit in browser. Downloads try Widevine AAC first for `Standard`/`High` and
  fall back to a local wrapper-lite on `127.0.0.1:12340` only if reachable; `Lossless` tries wrapper
  ALAC first. Manual wrapper-host and `.wvd` text fields are gone from Settings.
- **Native playback of Tidal/Qobuz:** `LocalOutput` (`local_audio.rs`) gained an HTTP Range reader for
  single-URL FLAC/MP3 streams (256 KiB read-ahead cache, HEAD/Content-Range size probe, bounded skip
  fallback if server ignores Range) and a virtual-offset DASH segment reader (parallel segment length
  probe, byte-capped LRU segment cache) feeding rodio's Symphonia `Decoder` on its existing worker
  thread. `HybridOutput` routes `tidal:`/`qobuz:` tracks there on all platforms without opening a
  browser (`prepare` skipped while a native-stream service is active). Downloads reuse
  `downloads.rs` (`Cipher::Clear` or bytes) with lofty tags.

### Verification and what cannot be done from login alone

- Rust unit tests: all pass (`cargo test --offline -p stopify-engine -p music-engine`), including new
  tests for PKCE, Tidal crypto (NIST vectors + round-trips), MPD expansion, fMP4→FLAC extraction,
  Qobuz MD5 signature and bundle-bucket round-trip, TTML parsing, and HTTP Range/DASH streaming against
  local test servers (seek across segment boundaries and Range-ignored servers).
- C++ `MusicTests` pass; Android Java (`javac` against `android-36`) and JNI C++ (`clang++ --target=aarch64-linux-android24 -fsyntax-only`)
  compile. Tidal MP4 `opts`/`byte_range` bugs from the prior pass were fixed (`byte_range` now honors
  HLS continuation offsets and returns `(offset, len)`).
- **Limits that login cannot remove:** a Spotify or Apple Music web login never hands over Widevine
  RSA device private keys, so native Widevine download paths still only work if a `.wvd` file exists
  (auto-detected at `~/.wvd` or `device.wvd`). Spotify avoids that with librespot Ogg downloads; Apple
  Music has no non-DRM download route and ALAC is FairPlay-only (needs wrapper-lite). Apple Widevine AAC
  and Tidal/Qobuz live endpoints were not exercised against real accounts in this environment.


### Follow-up: Spotify Ogg refusal fixed with system Widevine CDM (verified live)

Live testing on Linux showed Spotify refusing librespot Ogg audio keys with `AesKeyError` bytes `00 01`
(`error audio key 0 1`) on all three Vorbis tiers (320/160/96) while `login5` and metadata succeeded.
MediaHarbor made the same migration in v3.0.0 (away from PlayPlay/Ogg to Widevine AAC).

Instead of asking the user for a `.wvd`, Surco now hosts the system's own Widevine CDM library via
`cdm-host` (MIT, vendored at `Engine/stopify/vendor/cdm-host` with its MIT `LICENSE` and a small shim
patch closing each previous track's session). `spotify/native_cdm.rs` drives `CdmHost` on one worker
thread (the CDM is process-global and `!Send`). `download_aac` tries that system CDM first on Linux,
falls back to a `.wvd` file when one exists, and produces AAC with **zero `.wvd` required on Linux**.
`libre.rs` falls back to this AAC download whenever Spotify refuses a desktop Ogg key, and the fallback
no longer pre-checks `spotify_wvd`.

Three real-world MP4 format lessons fixed in `spotify/mp4.rs` thanks to that live run (unit tests and
synthetic fixtures alone had hidden them):
1. `tenc` offsets were 2 bytes off from the real ISO/IEC 23001-7 layout (cross-checked against ffmpeg
   `mov.c` and the downloaded file's bytes): `reserved` (byte 4), packed nibble `pattern` (byte 5 for
   v1), `isProtected` (byte 6), `iv_size` (byte 7), `KID` (8..24), then `constant_iv_size` byte + IV.
   Synthetic test fixtures were updated to the real spec layout too.
2. Spotify fragmented AAC uses **two `stsd` sample entries**: entry 1 `enca` and entry 2 plain `mp4a`
   for audio pre-roll (`roll` group). Fragments with `tfhd.default_sample_description_index == 2` are
   already clear and have no `senc`; only protected fragments are opened.
3. `clean_mp4` neutralizes `sinf`/`senc`/`saiz`/`saio`/`pssh` as same-size `free` boxes and `enca`→`frma`
   kind, and **folds extra `stsd` entries into `free` with `entry_count = 1`** (retargeting `tfhd`
   `default_sample_description_index` to 1), because Symphonia's `isomp4` rejects `stsd` with more than
   one sample entry. Preserving box sizes keeps every `trun`/`stco` sample offset byte-exact.

Verified live with the user's Spotify account: `Engine::download` returned `1` with no `.wvd`, produced
a 4.2 MB tagged `audio.m4a`; `ffprobe` reports the `aac` stream (248.8 s), `ffmpeg` decodes cleanly, and
Surco's `local_audio::open_source` decodes PCM and seeks to 60 s successfully.


### Follow-up 2: Apple Music AAC downloads without `.wvd` or wrapper (verified live, ~4 s/track)

Kotone web FairPlay was attempted first: `am-fps` (MIT, pure Rust SPC/CKC, verified against its 14
reference vectors) was vendored and tested against Apple's web license endpoints with the live
`media-user-token`. Apple returned HTTP 400 from `acquireWebPlaybackLicense` and 405 from
`streaming-key-delivery`, and 500 from `fpsRequest`. Reference `Kotone` docs describe it as an
**Offline SPC v2** toolkit (its TLLV carries `OfflineSync`) designed for the Store `/music/fps`
endpoint with Store session signing (`apple-auth`) — it is not a web-cookie license format. That
experiment and its vendored crate were removed rather than left as dead code.

Working Apple AAC path (login-only on Linux desktop):
- Reuses the **system Widevine CDM** (`cdm-host`) for Apple too — same local Chromium `libwidevinecdm.so`
  that already plays Apple Music Widevine in Chromium, with the existing `media-user-token` and
  `acquireWebPlaybackLicense` (`key-system: com.widevine.alpha`).
- `cdm-host` shim extended (MIT, vendored) to support `EncryptionScheme::kCbcs` with `tenc` pattern
  blocks as well as `kCenc`, and to report `usable_key_ids` from `OnSessionKeysChange` (`tenc` KID in
  Apple files can be all zeros while the loaded license key's KID is the real one).
- HLS source selection: tries catalog `enhancedHls` AAC variant (`cbcs` Widevine with `data:` PSSH keys);
  when `enhancedHls` carries only FairPlay `skd://` keys for a track, falls back to `webPlayback` and
  finds its **Widevine `ctr` flavor asset playlist** (`ctrp...` flavors, `METHOD=ISO-23001-7`, `cenc`
  scheme with 8-byte per-sample IVs and `data:;base64,<16-byte KID>` key URIs). Widevine `data:` URI
  recognition covers full PSSH boxes and bare 16-byte KIDs; PSSH box is wrapped from KID when needed.
- Two sample-key layouts handled:
  - `cbcs` streams with multiple sample descriptions: fragment 0 (sample description 1) is Apple's
    preview/prefetch slot encrypted with the public constant preview key
    (`32b8ade1769e26b1ffb8986352793fc6`, decrypted locally in Rust with constant IV from `tenc`);
    later fragments (`desc_index >= 2`) use CDM Widevine key batch decrypt. Single-description/`cenc`
    streams use the CDM key for all samples.
  - Fixed ISO `cbcs` partial-tail rule in `mp4.rs` (`open_cbcs_region`): CBC-decrypts only complete
    16-byte blocks and leaves a partial tail unchanged (matching ffmpeg/ISO), instead of applying CTR
    keystream to the tail. Test fixtures updated to match.
  - Batch decrypt moved into parallel C++ shim (`ch_decrypt_parallel`, 8 worker threads calling
    `cdm->Decrypt` concurrently): **CDM decrypt time dropped from ~18–20 s to ~2.5 s per track**.
- Verified live with the user's Apple account on 3 different tracks: all 3 downloaded `Ok(1)` in
  ~4.2–4.3 s per track (including tags/cover), produced ~255 kbps AAC 256-bitrate `.m4a` files of full
  duration (244–253 s), and `ffmpeg` decoded 20 s with zero errors and Surco's `local_audio` decoded
  full PCM windows and sought to 60 s.

Spotify & download UX optimizations in the same pass:
- `Spotify` remembers per session once Spotify refuses librespot Ogg keys (`ogg_keys_refused`); later
  tracks go straight to Widevine AAC without repeating librespot session/key round trips. Flag resets
  on sign-in/sign-out.
- Lyrics now fetch in parallel with audio (`fetch` + `fetch_audio` + `engine_lyrics` via `tokio::join!`)
  instead of before audio. Cover fetching stays after audio body write so a slow cover can never hold
  an already-downloaded song hostage (preserving `leaving_while_the_cover_loads` semantics).
- Segment downloads for Apple fetch in parallel batches of 16 via `try_join_all` on all platforms.
- Morphglass native spinner (`ActivityIndicatorView`) added: on downloading song cells (`SongCell`,
  white spokes above live `%` on cover art, default color on numbered rows, animated via
  `isAnimating()` guard) and inside the immediate "Downloading" notice (`Notice.picture`) from click
  time so user sees feedback during the first seconds.
