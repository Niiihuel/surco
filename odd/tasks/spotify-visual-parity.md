# Surco — Spotify visual parity (chrome, artists, preview cards)
Follow-up to `odd/tasks/spotify-section-polish.md` on `feat/gpui-desktop`.
Reference: user screenshots #1 (Surco) / #2 (Spotify) / #3 (favorite artists) / #4 (Made for you preview cards).
Planning: Opus. Code: Haiku workers.

## Specs

- **S1:** «mira las diferencias el diseño del sidebar los bordes, luego el button allí, y el gradiente en el inicio y el header no tienen los mismos tokens»
- **S2:** «y la secciones de artista que visualmente aun no tengo» (Your favorite artists, More like <artist>)
- **S3:** «estos componentes también me faltan pulirlo con sus animaciones y lógica» (Made for you preview cards)

## Pixel findings (screenshots, ~1.75–1.8x scale)

- Panels: both `#121212` on `#000`, 8px gap — tokens already right.
- Corners: Spotify panels and Now Playing cover are rounded 8px; Surco center/right panel top corners and the cover render square. GPUI content masks are rectangular, so children painting a background at a panel edge cover the parent's radius.
- Home gradient: Spotify top `#57171C` → `#251415` at ~190px → `#121212` by ~330px (extracted color under `rgba(0,0,0,.6)`→`#121212`, 332px tall layer). Surco top `#20272C` → `#181B1C`: slate fallback `0x30424D` at alpha 150, gradient stretched over the whole top section.
- Switch-to-video: Spotify pill sits *below* the cover (16px gap), 32px tall, bg ≈ `#222` (white 7%), 16px outlined icon, 14px bold label. Surco overlays it on the cover in black.
- Search header: divider is solid `#7C7C7C`-ish, clear icon 24px box.

## Tasks

- [x] **T1** (S1) [haiku] Panel corners, Now Playing header/cover/pill, search header tokens — `right_panel.rs`, `top_bar.rs`.
- [x] **T2** (S1, S2) [haiku] Home gradient layer, section header typography, "Your favorite artists" shelf (engine `Picks::Favorites`) — `home.rs`, engine.
- [x] **T3** (S3) [haiku, after T2] Made-for-you preview cards: 2-column grid, per-card track stepper with crossfade, Preview/more/add/play row — `home.rs`.
- [ ] **T4** [opus] Verify: `cargo test --workspace --locked`, clippy, visual check, commit.

## Log

- **L1:** Plan from code read + pixel sampling of screenshots #1/#2.
- **L2:** T1–T3 done by Haiku workers, reviewed inline. Opus fixes: rounded cover container in Now Playing; images carry their own radius in `cover()`, `media_card` and mix cards (GPUI clips children to rectangles, so artist portraits rendered square).
- **L3:** Xvfb with real profile data confirmed rounded panel corners, the Switch-to-video pill below the cover, the hidden header actions, "Tus artistas favoritos" and the 2-column preview cards. Later Xvfb runs presented black frames (environment issue, same with the change reverted), so circular portraits after the radius fix were not re-captured. `cargo test --workspace --locked`: 297 passed; clippy has only existing warnings. Not committed.

## Settings (S4)

- **S4:** «falta todo settings no tiene el mismo diseño aun, hay muchas diferencias de layout, animaciones, modificaciones visuales que permite spotify»

Source of truth: local Spotify desktop bundle `~/.local/share/spotify-launcher/install/usr/share/spotify/Apps/xpui.spa` → `xpui-routes-desktop-settings.{css,js}`, `i18n/{en,es-419}.json`.

Spotify tokens:
- Page `max-width 900; margin auto; padding 32; flex-col gap 24`. Header row: h1 `titleMedium` (24px bold) + filter search (collapsed icon that expands, placeholder «Buscar en Configuración»); rows/sections hide when they don't match, a matching section heading keeps all its rows.
- Section: flat (no card), `grid gap 8`, heading 16px bold white.
- Row: `grid 2fr 1fr; gap 8px 24px; padding-block 2px`; label 14px `#B3B3B3`, optional subtitle 12px subdued (gap 4); control cell right-aligned, centered.
- Toggle: track 42×24 r24 `#535353` (hover `#B3B3B3`), on `#1DB954` (hover `#1ED760`); knob 20×20 white at top/left 2, slides in 100ms; disabled opacity .4.
- Select: h32, r4, bg `#333` (hover `#2A2A2A` + white text), text 14px `#B3B3B3`, letter-spacing .24, padding 12/20, 12px caret `#A7A7A7`.
- Slider: 4px bar `#FFFFFF4D`, fill white → `#1DB954` on hover, 12px white thumb on hover.
- Text input: h40 r4 bg `#FFFFFF1A`; focus bg `#333` border `#535353`. Dialog: 372px, bg `#1F1F1F`, r8, p24; enter = translateY(10%)→0 + fade, 150ms `cubic-bezier(0,0,.2,1)`, backdrop `#000000B3`.

- [x] **T5** [haiku] Settings primitives + flat layout (`modals/settings.rs`).
- [x] **T6** [haiku, parallel] Engine `npv_on_play` setting («Mostrar el panel Estás escuchando al hacer clic en Reproducir»).
- [x] **T7** [haiku, after T5+T6] Header filter search, Spotify section order, new Display/Library rows.
- **L4:** Earlier black Xvfb frames were not an environment fault: `WAYLAND_DISPLAY` was still set, so the app opened on the real desktop. With it unset, Xvfb confirmed circular favorite-artist portraits with hover card and green play.
- **L5:** T5–T7 by Haiku. Opus fixes: opening Settings panicked (`hover style already set`: hover added on top of gpui_kit's ghost Button); filter icon used a raw `svg()` path that never painted, now `glyph("search")`. Xvfb confirmed flat Spotify layout, 42×24 toggles, `#333` selects, outlined secondary pills, SponsorBlock chips and live filter («calidad» → Calidad de audio). 302 tests pass; clippy only existing warnings. Not committed.
- **L6:** T8–T10 (Haiku): loudness levels, inline equalizer, track notifications, autostart, close-to-minimize. Xvfb: EQ drag/click and autostart write/remove (temporary `XDG_CONFIG_HOME`) confirmed; empty EQ select fixed by Opus. Commit `59f6363`.
- **L7:** S5 «revisa el header el componente de busqueda y el icono de la casa … traducelo tal cual». Tokens from `xpui-snapshot.css` (`.xLC8OrWuExkkvVyzV00Y`, `.RYFwfQTMR9mVodv10kWY`, `.IRoFtQPfYybnsl5DpVjw`, `.CcxhaSX4EOlYeP9zrYHt`, Encore `legacy-button` hover scale 1.04). T11 (Haiku) translated them; Xvfb confirmed rest/hover/focus states. Approximations: one 200ms hover curve for 50/150/220ms, focus ring snaps, no pressed scale. Commit `62e8152`.
- **L8:** S6 «whats new y activity … animación al pasar el cursor … tooltips … sidebar izquierdo». Static analysis of the local `xpui.spa` (`dwp-whats-new-feed`, `xpui-routes-buddy-feed`, generic tooltip `.BZtenCo63gr6Pz1mZxrC`); REA's live tools need a CDP target, which the packaged desktop app does not expose. T13–T17 by Haiku. Opus: kept gpui_kit tooltip placement on icon buttons (custom tooltips anchor at the cursor), fixed Quick Access titles truncating to "." on narrow centre panes (two columns). User chose Activity = listen-together rooms. Xvfb confirmed What's New, library, cards, activity panel. 305 tests pass.
- **L9:** S7 «falta el sidebar … footer … misma iconografía … escuchar juntos animación de arriba hacia abajo». Icons: indexed the 75 Encore icon modules in the `xpui.spa` chunks (`svgContent` per module), identified collapse/expand/view icons and wrote them to `.encore-assets/` (local, gitignored) with built-in fallbacks; the friends icon lives only in the V8 snapshot, so Lucide users-round stays. Reveal = Spotify keyframes `Po3M1ug49aVF4lqmy80J` (0fr→1fr rows + opacity, 400ms cubic-bezier(.4,0,.6,1)). T18–T23 by Haiku; Opus fixed back/forward leaving wide mode and the A–Z label. Xvfb caught and T23 fixed: invisible bar icons (GPUI svgs don't inherit colour), unfocused library search, cramped sort menu, fade-only reveal. Preview-card bottom corners (user report) fixed with a corner mask (T22). 307 tests pass.
