# Surco — Migración completa Desktop de limn a GPUI
Objective: Migrate Surco desktop completely from `limn`/`eframe` to up-to-date GPUI (`gpui-pre` + `gpui-component`), extracting a UI-agnostic `surco-engine` ready for Phase 2 mobile (native + FFI with REA).
Branch: `feat/gpui-desktop` (from `main`) | Delivery: `ask-on-risk` | Test runner: `cargo test --workspace`

## Specs

- **S1 — Complete up-to-date GPUI migration:** «vamos a cambiar surco de limn a GPUI de forma completa actualizado». All desktop Surco functionality (Home, Search, Artist/Album/Playlist, Library, Profile, Queue, Transport, Synced Lyrics, Video, Cinema, Settings, Equalizer, Import modal, LAN Handoff, Track Recognition, Onboarding, Replay/Wrapped, Listening Rooms/Jam, Crop, i18n, OS media keys) must run natively on GPUI without `limn`, `limn-egui`, `eframe`, or `vendor/eframe`.
- **S2 — GPUI stack choice:** «GPUI (Zed git actualizado) + gpui-component» — use the latest Zed GPUI snapshot compatible with `gpui-component` (`gpui-pre =0.3.14`, `gpui-pre-platform =0.3.14`, `gpui-component =0.11.0`, or equivalent pinned Zed snapshot if verified better), ensuring clean compilation on desktop (Linux/macOS/Windows).
- **S3 — Remove limn/eframe now & extract shared engine:** «Eliminar limn/eframe ahora (solo Desktop GPUI)» and «Rama limpia desde main (sin el WIP actual)». Extract the UI-agnostic Rust engine (`crates/engine` / `surco-engine`) with standalone atomic file persistence (compatible with existing Surco data paths), remove `limn`/`limn-egui`/`eframe`/`vendor/eframe`, and pause mobile/TV UI builds until Phase 2.
- **S4 — Phase 2 mobile readiness (deferred):** «luego ademas vamos a usar REA https://github.com/morluto/rea para crear la version movil ya que el tab bar en liquid glass queda obsoleto, la version movil requiere cambios completos.» / «Desktop GPUI primero; luego Mobile nativo + FFI». Phase 1 completes Desktop GPUI 100% while keeping the engine crate clean and UI-agnostic for Phase 2 native mobile + FFI.

## Tasks

- [x] **T1** (`S1, S3, S4`) [route: inline] Extract UI-agnostic `surco-engine` crate with atomic persistence, remove `limn`/`eframe`/`vendor/eframe`, and pass engine + domain tests | status: done | commit: `7728a1b`
- [x] **T2** (`S1, S2, S3`) [route: worker (context backstop)] Bootstrap GPUI + `gpui-component` desktop app shell, theme/tokens, async engine host bridge, and 3-pane + transport layout skeleton | status: done | commit: `f7e4b3f`
- [x] **T3** (`S1, S2`) [route: inline (worker quota unavailable)] Implement desktop pages (Home, Search, Artist, Album, Playlist, Library, Profile), Queue, and full Transport + media keys in GPUI | status: done | commit: `13fdbb7`
- [x] **T4** (`S1, S2`) [route: inline (worker quota unavailable)] Implement synced Lyrics, Video playback surface (`surco-video` -> GPUI `RenderImage`), and Cinema view in GPUI | status: done | commit: `50d31f7`
- [x] **T5** (`S1, S2`) [route: worker + inline completion] Implement desktop modals & tools (Settings, Equalizer, Import, LAN Handoff, Recognition, Onboarding, Replay/Wrapped, Rooms/Jam, Crop) in GPUI | status: done | commit: `04c3b55`
- [x] **T6** (`S1, S2, S3`) [route: inline] Update CI/docs (`ci.yml`, `shell.nix`, `README.md`) and run full workspace tests, clippy, build, and desktop verification | status: done | commit: `12a56b3`

## Log

- **L1 (2026-11-28):** User request verbatim: «como estas, vamos a cambiar surco de limn a GPUI de forma completa actualizado, luego ademas vamos a usar REA https://github.com/morluto/rea para crear la version movil ya que el tab bar en liquid glass queda obsoleto, la version movil requiere cambios completos.»
- **L2 (2026-11-28):** User decisions via `ask_user_question`:
  1. Base de Git: «Rama limpia desde main (sin el WIP actual)» — stashed `feat/player-video` WIP (`wip: feat/player-video before gpui migration`) and created `feat/gpui-desktop` from `main` (`1417f20`).
  2. Stack GPUI: «GPUI (Zed git actualizado) + gpui-component».
  3. Limn y Mobile: «Eliminar limn/eframe ahora (solo Desktop GPUI)».
  4. Fase 2 Mobile: «Desktop GPUI primero; luego Mobile nativo + FFI».
- **L3 (2026-11-28):** Exploration complete on `main` (`1417f20`). Verified `longbridge/gpui-component` `0.11.0` pins `gpui = { package = "gpui-pre", version = "=0.3.14" }` and `gpui_platform = { package = "gpui-pre-platform", version = "=0.3.14" }`. Forecast authored changed lines > 400 across full desktop migration (multi-slice work-unit commits; `ask-on-risk` deferred until publish).
- **L5 (2026-11-28):** Native review `gentle_review_run` for T1 (`baseRef=main`, `committedOnly=true`, `escalate` item 5) stopped at preflight with `lens_context_budget_exceeded` (36k deleted lines from removing `vendor/eframe` and old `limn` views; no authority created). Proceeding to T2 via `gentle-ai-worker` (context backstop); T2..T6 will be focused reviewable commits on top of `7728a1b`.
- **L6 (2026-11-28):** T2 implemented via `gentle-ai-worker` and committed (`f7e4b3f`). Added `gpui-kit = "0.11.0"`, bundled Figtree/Dela Gothic One fonts, Surco dark theme, reactive `HostBridge` + `SurcoApp` entity, 3-pane + top bar + transport GPUI shell, and 3 tests in `crates/app/tests/host_bridge.rs`. `cargo test --workspace` GREEN (241 passed, 0 failed, 4 ignored), `cargo build -p surco` GREEN (0 warnings). Assessing T2 (`baseRef=7728a1b`, `committedOnly=true`).
- **L7 (2026-11-28):** Native review on T2 hit `lens_context_budget_exceeded` (`Cargo.lock`). Completed T4 (`50d31f7`), T5 (`04c3b55`), T3 (`13fdbb7`), and T6 (`12a56b3`). `cargo build --workspace --locked` and `cargo test --workspace --locked` GREEN: 246 passed (245 unit/integration + 1 doctest), 0 failed, 4 network-ignored, 0 warnings in `surco` and `surco-engine`. Independent `gentle-ai-verify` for T3–T6 was unavailable due to subagent provider quota; native review on `f7e4b3f..12a56b3` stopped at preflight with `lens_context_budget_exceeded` (no authority created).
