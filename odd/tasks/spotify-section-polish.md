# Surco — Spotify section polish
Follow-up to `odd/tasks/spotify-gpui-parity.md` on `feat/gpui-desktop`.
Reference: screenshots #5–#10, desktop recording samples, and retained Web Player REA capture.

## Specs

- **S1:** «falta pulir los  bordes de cada seccion mira, ademas el header que se hace al scrollear y en el sidebar derecho como ves asi se debe ver el video.»
- **S2:** «hay que actualizar el dise;o del search mira el de spotify y nos falta la animacion al mover horizontalmente»
- **S3:** «y el dise;o de las recomendaciones de los artistas mira, que te lleva a ellos al ir a otro apartado [Image#8] eso debe ser regla global spotify eso lo aplica siempre mira aca en "show all" lo hace»
- **S4:** «y los buttons de follow tiene animacion, extrae todo esto con REA y hazlo igual»
- **S5:** «por ultimo te falta actualizar la posicion y el tama;o de la iconografia.»

## Tasks

- [x] **T1** (S1, S2) [worker + inline] Home section boundaries, sticky filters and animated carousel; commit: `3d442d9`.
- [x] **T2** (S2) [worker + inline] Search and Browse redesign, tested at 830 and 1600 px; commits: `0c1d104`, `de5dce7`.
- [x] **T3** (S3) [worker + verifier] Artist destinations and shared Show all navigation; local and independent checks passed, native review approved and acknowledged; commit: `b1332a4`.
- [x] **T4** (S1, S4, S5) [worker + inline] Check Now Playing video presentation, Follow and icon work; local checks passed; synthetic playback frames only; commits: `dcd5979`, `b859d7a`, `d88c68e`.

## Log

- **L1:** [Image#5] falta pulir los  bordes de cada seccion mira, ademas el header que se hace al scrollear y en el sidebar derecho como ves asi se debe ver el video. [Image#6] hay que actualizar el dise;o del search mira el de spotify y nos falta la animacion al mover horizontalmente [Image#7] y el dise;o de las recomendaciones de los artistas mira, que te lleva a ellos al ir a otro apartado [Image#8] eso debe ser regla global spotify eso lo aplica siempre mira aca en "show all" lo hace [Image#10] y los buttons de follow tiene animacion, extrae todo esto con REA y hazlo igual

  por ultimo te falta actualizar la posicion y el tama;o de la iconografia.
- **L2:** «continua con la implementacion». Resumed with committed Follow/video-control/icon/menu work and uncommitted Home and Search changes. Initial app check passed with an unused Home import. REA explorer `mx1e2xgq-n-xeui` found a dedicated `/section/…` route in the public web bundle but no recorded click tying every Show all to it; the existing Surco inline toggles are not destination navigation.
- **L3:** T3 is one coupled engine/UI work unit (`de5dce7..b1332a4`, 716 diff lines). `job-49` verified Home Show all → Back → Forward without playback. Independent findings about stale same-seed clicks, Search track actions and last-track radio pause were fixed and regression-tested before the commit.
- **L4:** T4 Xvfb confirmed Follow synchronization between Artist and Now Playing, representative icon alignment and rendered FFmpeg fixture frames. The media switch no longer clicks the album underneath; the cover remains an independent link. `job-50`: 297 workspace tests passed, 4 ignored; Clippy (existing warnings), build and diff check passed. Real stream fetching/decoding and native mobile builds were not checked.
- **L5:** Independent verifier confirmed all five section probes and workspace compilation. Native review `review-f070dac8f9136130` approved and acknowledged exactly `de5dce7..b1332a4`. Non-blocking follow-ups: shared availability rules, render-time snapshots, overflow for short discographies, stale-click feedback. No push.
