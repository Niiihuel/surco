use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{prelude::*, *};
use surco_core::Track;
use surco_engine::wrapped::WrappedReport;

use crate::{host::SurcoApp, icons::bundled_glyph};

use super::{
    components::{
        cards::{self, PackState},
        chrome::{equalizer, footer_height, StoryChrome},
        foil_preview,
        media::{self, CrateState},
        summary,
    },
    fx::{
        glow::{self, GlowBox, GlowStyle},
        grain, loader, Effect, Effects, Tilt,
    },
    input::{self, PageScroll},
    motion::{self, phase, PAGE},
    slides::{self, grouped, Slide},
    text_fit::{Fit, FitCache},
    tokens::{hairline, SlidePalette, TypeRole, CONTROL, FRAME_RADIUS, SURFACE, WHITE},
};

pub(super) const PORTRAIT: f32 = 384. / 848.;
/// Seconds into a slide that render it fully revealed: the leaving page, reduced motion.
const SETTLED: f32 = 1.0e6;
/// The soft box behind tease headlines. 72 % is the least that keeps every tease ink at 3:1 or
/// more over the field's brightest stop (pale cyan); on the bare ground it stays near invisible.
const HEADLINE_GLOW: GlowStyle = GlowStyle {
    fill: 0x141414,
    alpha: 0.72,
    radius: 18.,
    inner_fade: 10.,
    outer_fade: 22.,
};
const HEADLINE_PAD: (f32, f32) = (14., 20.); // (vertical, horizontal), logical px
const HEADLINE_SIZES: (f32, f32, f32) = (20., 34., 1.); // min, max, step
const HEADLINE_LINES: u8 = 3;
const HEADLINE_LEADING: f32 = 32. / 27.;

/// The slide being pushed off screen, frozen on its last field frame.
struct Leaving {
    slide: Slide,
    since: Instant,
    image: Option<Arc<RenderImage>>,
    /// The headline glow of the leaving page, handed over from the story's own box.
    glow: Option<Arc<RenderImage>>,
    forward: bool,
    active: usize,
}

/// The slides whose body is the plain tease layout: a headline, a number and a detail.
fn tease_headline(slide: Slide) -> bool {
    matches!(
        slide,
        Slide::MinutesTease
            | Slide::AgeTease
            | Slide::GenreCount
            | Slide::SongsTease
            | Slide::MusicPlaceTease
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StoryAction {
    Back,
    Previous,
    Next,
    PrevItem,
    NextItem,
    Close,
    Mute,
    TogglePlay,
    Share,
    Top20,
}

impl StoryAction {
    pub(super) fn element_id(self) -> &'static str {
        match self {
            Self::Back | Self::Previous | Self::Close => "wrapped-back",
            Self::Next => "wrapped-next",
            Self::PrevItem => "wrapped-prev-item",
            Self::NextItem => "wrapped-next-item",
            Self::Mute => "wrapped-mute",
            Self::TogglePlay => "wrapped-now-playing",
            Self::Share => "wrapped-share",
            Self::Top20 => "wrapped-top20",
        }
    }
}

pub(super) struct StoryClosed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DrawerKind {
    Songs,
    Albums,
    Artists,
}

/// The TOP 20 drawer over a list slide: when it opened, its scroll handle, and the unfolded row.
pub(crate) struct Drawer {
    pub kind: DrawerKind,
    pub opened: Instant,
    pub expanded: Option<(usize, Instant)>,
    pub scroll: ScrollHandle,
}

/// The open story owns the report snapshot and the active navigation state.
pub(crate) struct WrappedStory {
    /// The app that owns the covers and audio player; the story reads playback & artwork from it.
    app: WeakEntity<SurcoApp>,
    report: WrappedReport,
    sequence: Vec<Slide>,
    index: usize,
    since: Instant,
    motion: bool,
    muted: bool,
    /// True when the listener explicitly paused the current song via play/pause.
    paused_by_user: bool,
    /// True once the listener has navigated past the first song (hides swipe-up hint).
    navigated: bool,
    /// The song last sent to the player, so each slide asks for its own only once.
    sounding: Option<String>,
    copied: bool,
    focus: FocusHandle,
    return_focus: FocusHandle,
    scroll: PageScroll,
    texture: Option<Arc<RenderImage>>,
    glyphs: Option<Arc<loader::LoaderArt>>,
    pub(super) effects: Effects,
    tilt: Tilt,
    leaving: Option<Leaving>,
    fit: FitCache,
    glow: GlowBox,
    /// A row the listener tapped on a list slide, which stops the automatic cycle.
    picked: Option<(usize, Instant)>,
    crate_state: CrateState,
    pack_state: PackState,
    artists_page: usize,
    summary_page: usize,
    drawer: Option<Drawer>,
    _window_observers: [Subscription; 2],
}

impl EventEmitter<StoryClosed> for WrappedStory {}

impl WrappedStory {
    pub(super) fn new(
        report: WrappedReport,
        motion: bool,
        app: WeakEntity<SurcoApp>,
        return_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let now = Instant::now();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.on_release_in(window, |story, window, _| {
            story.effects.unmount(window);
            story.glow.clear(window);
            story.retire_leaving(window);
        })
        .detach();
        let window_observers = [
            cx.observe_window_activation(window, |story, window, cx| {
                story.effects.window_changed(window);
                cx.notify();
            }),
            cx.observe_window_visibility(window, |story, _, window, cx| {
                story.effects.window_changed(window);
                cx.notify();
            }),
        ];
        cx.spawn(async move |story, cx| {
            let (grain, art) = cx
                .background_executor()
                .spawn(async { (grain::texture(), loader::load()) })
                .await;
            let _ = story.update(cx, |story, cx| {
                story.texture = Some(grain);
                story.glyphs = Some(art);
                cx.notify();
            });
        })
        .detach();
        Self {
            sequence: Slide::sequence(&report),
            app,
            report,
            index: 0,
            since: now,
            motion,
            muted: false,
            paused_by_user: false,
            navigated: false,
            copied: false,
            focus,
            return_focus,
            scroll: PageScroll::default(),
            texture: None,
            glyphs: None,
            effects: Effects::default(),
            tilt: Tilt::default(),
            leaving: None,
            fit: FitCache::default(),
            glow: GlowBox::default(),
            picked: None,
            sounding: None,
            crate_state: CrateState::new(now),
            pack_state: PackState::default(),
            artists_page: 0,
            summary_page: 0,
            drawer: None,
            _window_observers: window_observers,
        }
    }

    fn current(&self) -> Slide {
        self.sequence[self.index]
    }

    /// Debug builds only: shows the first slide whose name matches, ignoring case.
    #[cfg(debug_assertions)]
    pub(super) fn jump_to(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self
            .sequence
            .iter()
            .position(|slide| format!("{slide:?}").eq_ignore_ascii_case(name))
        {
            Some(index) => {
                self.reveal(index, Instant::now(), window);
                cx.notify();
            }
            None => {
                let names: Vec<String> = self
                    .sequence
                    .iter()
                    .map(|slide| format!("{slide:?}"))
                    .collect();
                eprintln!(
                    "no Wrapped slide named {name:?}; slides: {}",
                    names.join(", ")
                );
            }
        }
    }

    pub(crate) fn drawer(&self) -> Option<&Drawer> {
        self.drawer.as_ref()
    }

    pub(crate) fn drawer_mut(&mut self) -> Option<&mut Drawer> {
        self.drawer.as_mut()
    }

    pub(crate) fn close_drawer(&mut self) {
        self.drawer = None;
        // Keep whatever song the user picked, or let the slide restore its own if unpaused.
        if !self.paused_by_user {
            self.sounding = None;
        }
    }

    pub(crate) fn set_drawer_song(&mut self, song_id: &str) {
        if self.sounding.as_deref() == Some(song_id) {
            self.paused_by_user = !self.paused_by_user;
        } else {
            self.sounding = Some(song_id.to_owned());
            self.muted = false;
            self.paused_by_user = false;
        }
    }

    pub(crate) fn report(&self) -> &WrappedReport {
        &self.report
    }

    pub(crate) fn motion(&self) -> bool {
        self.motion
    }

    pub(crate) fn muted(&self) -> bool {
        self.muted
    }

    /// Reads the live audio player state `(current_track_id, is_playing)` from `SurcoApp`.
    fn playback_status(&self, cx: &mut Context<Self>) -> (Option<String>, bool) {
        self.app
            .update(cx, |app, _| {
                (
                    app.bridge.state.current().map(|t| t.id.clone()),
                    app.bridge.state.player.playing,
                )
            })
            .unwrap_or((None, false))
    }

    /// A decoded cover once the engine has downloaded it, otherwise None.
    fn cover(&self, url: Option<&str>, cx: &mut Context<Self>) -> Option<Arc<Image>> {
        self.app.update(cx, |app, _| app.cover(url)).ok().flatten()
    }

    fn reveal(&mut self, index: usize, now: Instant, window: &mut Window) {
        let from = self.current();
        let active = self.active(now).0;
        let image = self.effects.take();
        self.effects.clear(window);
        self.retire_leaving(window);
        if self.motion && from != Slide::Loading {
            self.leaving = Some(Leaving {
                slide: from,
                since: now,
                image,
                glow: self.glow.take(),
                forward: index > self.index,
                active,
            });
        } else {
            self.glow.clear(window);
            if let Some(image) = image {
                let _ = window.drop_image(image);
            }
        }
        if index > 2 {
            self.navigated = true;
        }
        self.index = index;
        self.since = now;
        self.copied = false;
        self.picked = None;
        self.paused_by_user = false;
        self.tilt = Tilt::default();
        if self.sequence[index] == Slide::Albums {
            self.crate_state = CrateState::new(now);
        } else if self.sequence[index] == Slide::TopArtists {
            self.artists_page = 0;
        } else if self.sequence[index] == Slide::Summary {
            self.summary_page = 0;
        }
    }

    fn retire_leaving(&mut self, window: &mut Window) {
        if let Some(leaving) = self.leaving.take() {
            for image in [leaving.image, leaving.glow].into_iter().flatten() {
                let _ = window.drop_image(image);
            }
        }
    }

    /// The fitted headline and the glow box size for a tease slide's title at this frame width.
    fn headline_fit(&self, title: &str, width: Pixels, cx: &App) -> (Fit, Size<Pixels>) {
        let box_width = width * 0.92;
        let text_width = box_width - px(HEADLINE_PAD.1 * 2.);
        let fit = self.fit.fit(
            title,
            font(TypeRole::Headline.family()),
            text_width,
            HEADLINE_LINES,
            HEADLINE_SIZES,
            cx,
        );
        let height =
            fit.lines as f32 * f32::from(fit.size) * HEADLINE_LEADING + HEADLINE_PAD.0 * 2.;
        (fit, size(box_width, px(height)))
    }

    /// The highlighted row of a list slide and the seconds since it took the highlight.
    fn active(&self, now: Instant) -> (usize, f32) {
        let rows = self.current().rows(&self.report).len().max(1);
        if let Some((row, at)) = self.picked {
            return (row.min(rows - 1), now.duration_since(at).as_secs_f32());
        }
        let elapsed = now.duration_since(self.since).as_secs_f32();
        let cycle = elapsed - motion::ROW_STAGGER * rows as f32 - 0.5;
        if !self.motion || self.paused_by_user || cycle < 0. {
            return (0, elapsed);
        }
        let turn = (cycle / motion::ROW_CYCLE).floor();
        (turn as usize % rows, cycle - turn * motion::ROW_CYCLE)
    }

    /// Sends a click to the app outside this render, where the player lives.
    fn tell_app(&self, id: String, cx: &mut Context<Self>) {
        let app = self.app.clone();
        cx.defer(move |cx| {
            let _ = app.update(cx, |app, cx| {
                app.dispatch(surco_engine::UiAction::Clicked { id }, cx);
            });
        });
    }

    /// Plays a row's song, or toggles play/pause if that exact song is already active.
    pub(super) fn toggle_row_song(
        &mut self,
        index: usize,
        song_id: String,
        cx: &mut Context<Self>,
    ) {
        let already_active = self.sounding.as_deref() == Some(song_id.as_str());
        self.picked = Some((index, Instant::now()));
        if already_active {
            let (_, playing) = self.playback_status(cx);
            if playing && !self.muted {
                self.paused_by_user = true;
                self.tell_app("wrapped-pause".into(), cx);
            } else {
                self.muted = false;
                self.paused_by_user = false;
                self.tell_app(format!("wrapped-toggle:{song_id}"), cx);
            }
        } else {
            self.muted = false;
            self.paused_by_user = false;
            self.sounding = Some(song_id.clone());
            self.tell_app(format!("wrapped-song:{song_id}"), cx);
        }
        cx.notify();
    }

    pub(super) fn turn_crate(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.report.top_albums.len().min(5);
        if self.crate_state.advance(count, forward, Instant::now()) {
            self.paused_by_user = false;
            cx.notify();
        }
    }

    pub(super) fn rip_pack(&mut self, cx: &mut Context<Self>) {
        if self.pack_state.rip(Instant::now()) {
            self.paused_by_user = false;
            cx.notify();
        }
    }

    pub(super) fn flip_pack_card(&mut self, cx: &mut Context<Self>) {
        self.pack_state.flip(Instant::now());
        cx.notify();
    }

    pub(super) fn turn_pack(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.report.top_artists.len().min(5);
        if self.pack_state.turn(count, forward, Instant::now()) {
            self.paused_by_user = false;
            cx.notify();
        }
    }

    pub(super) fn turn_artists_page(&mut self, forward: bool, cx: &mut Context<Self>) {
        let pages = self.report.top_artists.len().min(5) + 1;
        if forward && self.artists_page + 1 < pages {
            self.artists_page += 1;
            cx.notify();
        } else if !forward && self.artists_page > 0 {
            self.artists_page -= 1;
            cx.notify();
        }
    }

    pub(super) fn set_artists_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let pages = self.report.top_artists.len().min(5) + 1;
        self.artists_page = page.min(pages.saturating_sub(1));
        cx.notify();
    }

    pub(super) fn turn_summary_page(&mut self, forward: bool, cx: &mut Context<Self>) {
        if forward && self.summary_page < 2 {
            self.summary_page += 1;
            cx.notify();
        } else if !forward && self.summary_page > 0 {
            self.summary_page -= 1;
            cx.notify();
        }
    }

    pub(super) fn set_summary_page(&mut self, page: usize, cx: &mut Context<Self>) {
        self.summary_page = page.min(2);
        cx.notify();
    }

    /// The thermal field on screen, for the drawer's glow.
    pub(crate) fn field_image(&self) -> Option<Arc<RenderImage>> {
        self.effects.current()
    }

    /// Resolves the preview track that should currently play for this slide & interactive sub-state.
    fn active_preview(&self, active_row: usize) -> Option<Track> {
        let slide = self.current();
        match slide {
            Slide::Albums => {
                let count = self.report.top_albums.len().min(5);
                self.crate_state
                    .album_index(count)
                    .and_then(|idx| self.report.top_albums.get(idx))
                    .and_then(|album| album.preview.clone())
                    .or_else(|| slide.preview(&self.report).cloned())
            }
            Slide::ArtistPack => {
                let count = self.report.top_artists.len().min(5);
                if self.pack_state.opened {
                    let idx = self.pack_state.artist_index(count);
                    self.report
                        .top_artists
                        .get(idx)
                        .and_then(|artist| artist.preview.clone())
                } else {
                    slide.preview(&self.report).cloned()
                }
            }
            Slide::TopArtists if self.artists_page > 0 => {
                let idx = self.artists_page - 1;
                self.report
                    .top_artists
                    .get(idx)
                    .and_then(|artist| artist.preview.clone())
                    .or_else(|| slide.preview(&self.report).cloned())
            }
            _ => {
                let rows = slide.rows(&self.report);
                rows.get(active_row)
                    .and_then(|row| row.track)
                    .or_else(|| slide.preview(&self.report))
                    .cloned()
            }
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.effects.unmount(window);
        self.glow.clear(window);
        self.retire_leaving(window);
        self.return_focus.focus(window, cx);
        cx.emit(StoryClosed);
    }

    pub(super) fn perform(
        &mut self,
        action: StoryAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // While the drawer is open, Escape closes only it and the page keeps its slide.
        if self.drawer.is_some() {
            if action == StoryAction::Close {
                self.close_drawer();
            }
            cx.notify();
            return;
        }
        match action {
            StoryAction::Close => self.close(window, cx),
            StoryAction::Top20 => {
                let kind = match self.current() {
                    Slide::TopArtists => DrawerKind::Artists,
                    Slide::TopAlbums | Slide::Albums => DrawerKind::Albums,
                    _ => DrawerKind::Songs,
                };
                self.drawer = Some(Drawer {
                    kind,
                    opened: Instant::now(),
                    expanded: None,
                    scroll: ScrollHandle::new(),
                });
            }
            StoryAction::Back if self.index <= 1 => self.close(window, cx),
            StoryAction::Back | StoryAction::Previous => {
                if self.index > 1 {
                    self.reveal(self.index - 1, Instant::now(), window);
                }
            }
            StoryAction::Next => {
                if self.index + 1 < self.sequence.len() {
                    self.reveal(self.index + 1, Instant::now(), window);
                } else {
                    self.close(window, cx);
                }
            }
            StoryAction::NextItem => match self.current() {
                Slide::Albums => self.turn_crate(true, cx),
                Slide::ArtistPack => self.turn_pack(true, cx),
                Slide::TopArtists => self.turn_artists_page(true, cx),
                Slide::Summary => self.turn_summary_page(true, cx),
                _ => {}
            },
            StoryAction::PrevItem => match self.current() {
                Slide::Albums => self.turn_crate(false, cx),
                Slide::ArtistPack => self.turn_pack(false, cx),
                Slide::TopArtists => self.turn_artists_page(false, cx),
                Slide::Summary => self.turn_summary_page(false, cx),
                _ => {}
            },
            StoryAction::Mute => {
                self.muted = !self.muted;
                if self.muted {
                    self.tell_app("wrapped-pause".into(), cx);
                } else {
                    self.paused_by_user = false;
                    let active = self.active(Instant::now()).0;
                    if let Some(track) = self.active_preview(active) {
                        self.sounding = Some(track.id.clone());
                        self.tell_app(format!("wrapped-song:{}", track.id), cx);
                    } else {
                        self.tell_app("wrapped-resume".into(), cx);
                    }
                }
            }
            StoryAction::TogglePlay => {
                let (_, playing) = self.playback_status(cx);
                let active = self.active(Instant::now()).0;
                if playing && !self.muted {
                    self.paused_by_user = true;
                    self.tell_app("wrapped-pause".into(), cx);
                } else {
                    self.muted = false;
                    self.paused_by_user = false;
                    if let Some(track) = self.active_preview(active) {
                        self.sounding = Some(track.id.clone());
                        self.tell_app(format!("wrapped-song:{}", track.id), cx);
                    } else {
                        self.tell_app("wrapped-resume".into(), cx);
                    }
                }
            }
            StoryAction::Share => {
                let copy = self.current().copy(&self.report);
                let content = [
                    Some(copy.title),
                    copy.number,
                    copy.detail,
                    Some(format!("Surco Wrapped {}", self.report.period.year())),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("\n");
                if !crate::share(&content) {
                    cx.write_to_clipboard(ClipboardItem::new_string(content));
                    self.copied = true;
                }
            }
        }
        cx.notify();
    }

    fn tilt_to(&mut self, tilt: Tilt, cx: &mut Context<Self>) {
        if self.tilt != tilt {
            self.tilt = tilt;
            cx.notify();
        }
    }
}

impl WrappedStory {
    /// Collects decoded album/track covers for mosaic grids and carousels.
    fn track_covers(&self, limit: usize, cx: &mut Context<Self>) -> Vec<Option<Arc<Image>>> {
        self.report
            .top_tracks
            .iter()
            .take(limit)
            .map(|r| self.cover(r.item.artwork_url.as_deref(), cx))
            .collect()
    }

    fn album_covers(&self, limit: usize, cx: &mut Context<Self>) -> Vec<Option<Arc<Image>>> {
        self.report
            .top_albums
            .iter()
            .take(limit)
            .map(|r| {
                let url = r
                    .item
                    .artwork_url
                    .as_deref()
                    .or_else(|| r.preview.as_ref().and_then(|t| t.artwork_url.as_deref()));
                self.cover(url, cx)
            })
            .collect()
    }

    fn artist_covers(&self, limit: usize, cx: &mut Context<Self>) -> Vec<Option<Arc<Image>>> {
        self.report
            .top_artists
            .iter()
            .take(limit)
            .map(|r| {
                let url = r
                    .item
                    .artwork_url
                    .as_deref()
                    .or_else(|| r.preview.as_ref().and_then(|t| t.artwork_url.as_deref()));
                self.cover(url, cx)
            })
            .collect()
    }

    fn artist_song_covers(&self, limit: usize, cx: &mut Context<Self>) -> Vec<Option<Arc<Image>>> {
        self.report
            .top_artists
            .iter()
            .take(limit)
            .map(|r| {
                let url = r.preview.as_ref().and_then(|t| t.artwork_url.as_deref());
                self.cover(url, cx)
            })
            .collect()
    }

    /// The slide's copy and its data animation at `t` seconds since it was revealed.
    #[allow(clippy::too_many_arguments)]
    fn body(
        &self,
        slide: Slide,
        t: f32,
        now: Instant,
        motion_on: bool,
        active: (usize, f32),
        playing_song: Option<&str>,
        is_playing: bool,
        effect_image: Option<Arc<RenderImage>>,
        width: Pixels,
        frame_width: Pixels,
        frame_height: Pixels,
        headline_glow: Option<Arc<RenderImage>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let ink = slide.palette().ink();
        let title_in = phase(t, motion::TITLE);
        let detail_in = phase(t, motion::DETAIL);
        let column = || div().w_full().flex().flex_col().items_center().gap(px(10.));
        let copy = slide.copy(&self.report);

        match slide {
            // 01:07–01:09: Full-bleed tall upper artwork + slot-machine rolling date & time.
            Slide::Intro => {
                let Some(play) = self.report.first_play.as_ref() else {
                    return column().child(
                        TypeRole::Headline
                            .apply(div(), width)
                            .text_color(ink)
                            .child("Empecemos desde el principio"),
                    );
                };
                let (tm, td, th, tmin) =
                    slides::local_parts(play.played_at).unwrap_or((0, 1, 0, 0));
                let (m, d, h, min, drift) = if motion_on {
                    motion::date_roll(t, tm, td, th, tmin)
                } else {
                    (tm, td, th, tmin, 0.)
                };
                let (day_text, clock_text) = slides::format_day_clock(m, d, h, min);
                let cover = self.cover(play.track.artwork_url.as_deref(), cx);
                let hero_h = frame_height * 0.48;
                let line = |text: String| {
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(30.))
                        .line_height(px(34.))
                        .text_color(ink)
                        .child(text)
                };
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.))
                    .child(div().w(frame_width).h(hero_h).overflow_hidden().child(art(
                        cover,
                        frame_width,
                        hero_h,
                        px(0.),
                    )))
                    .child(
                        TypeRole::Body
                            .apply(div(), width)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(14.))
                            .text_color(ink)
                            .child("Empecemos desde el principio"),
                    )
                    .child(
                        div().overflow_hidden().child(
                            div()
                                .relative()
                                .top(px(18. * drift))
                                .opacity(1. - drift * 0.5)
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(2.))
                                .child(line(day_text))
                                .child(line(clock_text)),
                        ),
                    )
            }

            // 01:10–01:16: Large settled square cover + coral moment copy + animated swipe-up hint.
            Slide::FirstSong => {
                let Some(play) = self.report.first_play.as_ref() else {
                    return column();
                };
                let (day, clock) = slides::local_moment(play.played_at)
                    .unwrap_or_else(|| ("1 de enero".into(), "12:00 a. m.".into()));
                let settle = phase(t, (0., 0.50));
                let target_side = (width * 0.78).min(frame_height * 0.39);
                let side = target_side * (0.90 + 0.10 * settle);
                let cover = self.cover(play.track.artwork_url.as_deref(), cx);
                let show_hint = !self.navigated && t > 2.6;
                let hint_in = phase(t, (2.6, 0.45));
                let hint_bob = if motion_on {
                    ((t - 2.6).max(0.) * 2.8).sin() * 6.
                } else {
                    0.
                };
                column()
                    .relative()
                    .child(
                        div()
                            .opacity(settle)
                            .shadow_lg()
                            .child(art(cover, side, side, px(4.))),
                    )
                    .child(rise(
                        TypeRole::Body
                            .apply(div(), width)
                            .pt(px(8.))
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(15.))
                            .text_color(ink)
                            .child(format!("El {day} a las {clock}")),
                        phase(t, (0.28, 0.35)),
                    ))
                    .child(rise(
                        TypeRole::Body
                            .apply(div(), width)
                            .text_size(px(14.))
                            .text_color(rgba(0xf08a80d9))
                            .child(format!(
                                "Tu primera canción de {}",
                                self.report.period.year()
                            )),
                        phase(t, (0.52, 0.35)),
                    ))
                    .child(rise(
                        TypeRole::Headline
                            .apply(div(), width)
                            .w(relative(0.92))
                            .text_size(px(24.))
                            .line_height(px(28.))
                            .text_color(ink)
                            .child(format!("{} de {}", play.track.title, play.track.artist)),
                        phase(t, (0.82, 0.38)),
                    ))
                    .when(show_hint, |d| {
                        d.child(
                            div()
                                .mt(px(8.))
                                .relative()
                                .top(px(hint_bob))
                                .opacity(hint_in * 0.92)
                                .px(px(14.))
                                .py(px(7.))
                                .rounded_full()
                                .bg(rgba(0x121212b8))
                                .border_1()
                                .border_color(rgba(0xfaf9f62e))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(bundled_glyph("arrow-up", 13., WHITE))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(WHITE))
                                        .child("Deslizá hacia arriba para descubrir más"),
                                ),
                        )
                    })
            }

            // 01:25–01:36: Staged count-up with milestone pop, color ramp, and hours/songs detail.
            Slide::Minutes => {
                let total_mins = self.report.totals.minutes();
                let count = motion::minutes(t, total_mins);
                let end = motion::minutes_duration(total_mins);
                let summary_in = phase(t, (end + 0.15, 0.40));
                let base_size = (f32::from(width) * 0.185).clamp(44., 82.);
                let num_size = base_size * count.pop;
                column()
                    .child(
                        TypeRole::Body
                            .apply(div(), width)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(15.))
                            .text_color(count.ink)
                            .opacity(count.praise_in * title_in)
                            .child(count.praise),
                    )
                    .child(
                        div()
                            .font_family(TypeRole::Display.family())
                            .text_size(px(num_size))
                            .line_height(px(num_size * 1.04))
                            .text_color(count.ink)
                            .child(grouped(count.value)),
                    )
                    .child(
                        TypeRole::Headline
                            .apply(div(), width)
                            .text_size(px(23.))
                            .line_height(px(27.))
                            .text_color(count.ink)
                            .opacity(title_in)
                            .child(copy.title),
                    )
                    .child(
                        TypeRole::Body
                            .apply(div(), width)
                            .w(relative(0.86))
                            .pt(px(8.))
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(count.ink)
                            .opacity(summary_in * 0.92)
                            .child(slides::listening_summary(
                                total_mins,
                                self.report.totals.plays,
                            )),
                    )
            }

            // 01:41–01:47: GIANT ~190px slot-rolling numeral + era explanation text.
            Slide::ListeningAge => {
                let years = self.report.listening_age.map_or(0, |age| age.years.into());
                let (value, drift) = motion::roll(t, years);
                let giant = (f32::from(width) * 0.50).clamp(112., 196.);
                let era_in = phase(t, (motion::ROLL + 0.12, 0.42));
                column()
                    .child(rise(
                        TypeRole::Body
                            .apply(div(), width)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(16.))
                            .text_color(ink)
                            .child(copy.title),
                        title_in,
                    ))
                    .child(
                        div().overflow_hidden().child(
                            div()
                                .relative()
                                .top(px(giant * 0.35 * drift))
                                .opacity(1. - drift * 0.55)
                                .font_family(TypeRole::Display.family())
                                .text_size(px(giant))
                                .line_height(px(giant * 0.98))
                                .text_color(ink)
                                .child(value.to_string()),
                        ),
                    )
                    .children(copy.detail.map(|detail| {
                        TypeRole::Body
                            .apply(div(), width)
                            .w(relative(0.88))
                            .pt(px(8.))
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(rgba(0x8e95f7e6))
                            .opacity(era_in)
                            .child(detail)
                    }))
            }

            // 01:57–02:10: Top Genres — active row turns CRISP WHITE with white equalizer,
            // inactive rows shift color (coral / lime / lavender) with SVG play icon!
            Slide::TopGenres => {
                let rows = slide.rows(&self.report);
                let rule = hairline(1.);
                let cycle_palettes = [
                    SlidePalette::Coral,
                    SlidePalette::Lime,
                    SlidePalette::Lavender,
                    SlidePalette::Coral,
                    SlidePalette::Lime,
                ];
                let accent = cycle_palettes[active.0 % cycle_palettes.len()];
                let accent_ink = accent.ink();
                let accent_hex = accent.hex();
                let eq = equalizer(Duration::from_secs_f32(t), is_playing);

                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(rise(
                        TypeRole::Headline
                            .apply(div(), width)
                            .text_size(px(20.))
                            .line_height(px(24.))
                            .text_center()
                            .pb(px(16.))
                            .text_color(accent_ink)
                            .child(copy.title),
                        title_in,
                    ))
                    .children(rows.into_iter().enumerate().map(|(index, row)| {
                        let appear = phase(t, (0.18 + index as f32 * motion::ROW_STAGGER, 0.35));
                        let is_active = index == active.0;
                        let grow = if is_active {
                            motion::ease_out(active.1 / 0.24)
                        } else {
                            0.
                        };
                        let size = 21. + 7. * grow;
                        let row_color = if is_active { rgb(WHITE) } else { accent_ink };
                        let row_hex = if is_active { WHITE } else { accent_hex };
                        let song_id = row.track.map(|t| t.id.clone());
                        let row_playing = is_active
                            && is_playing
                            && song_id.as_deref().is_none_or(|id| {
                                playing_song.is_none() || playing_song == Some(id)
                            });

                        div()
                            .id(("wrapped-row", index))
                            .relative()
                            .top(px(16. * (1. - appear)))
                            .opacity(appear)
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_3()
                            .py(px(11. + 7. * grow))
                            .border_t(rule)
                            .border_color(rgba(0xfaf9f62e))
                            .cursor_pointer()
                            .on_click(cx.listener(move |story, event: &ClickEvent, _, cx| {
                                if event.standard_click() {
                                    if let Some(song) = song_id.clone() {
                                        story.toggle_row_song(index, song, cx);
                                    } else {
                                        story.picked = Some((index, Instant::now()));
                                        cx.notify();
                                    }
                                }
                                cx.stop_propagation();
                            }))
                            .child(
                                div()
                                    .w(px(18.))
                                    .flex_shrink_0()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(row_color)
                                    .child((index + 1).to_string()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .text_left()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .font_family(TypeRole::Display.family())
                                            .text_size(px(size))
                                            .line_height(px(size * 1.12))
                                            .text_color(row_color)
                                            .truncate()
                                            .child(row.name),
                                    )
                                    .when(grow > 0.05, |el| {
                                        el.child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(rgba(0xfaf9f6a8))
                                                .opacity(grow)
                                                .child(if row_playing {
                                                    "Tocá para pausar"
                                                } else {
                                                    "Tocá para reproducir"
                                                }),
                                        )
                                    }),
                            )
                            .child(if row_playing {
                                div()
                                    .flex()
                                    .items_end()
                                    .gap(px(2.5))
                                    .h(px(15.))
                                    .children(eq.map(|height| {
                                        div().w(px(2.5)).h(px(height)).rounded_full().bg(rgb(WHITE))
                                    }))
                                    .into_any_element()
                            } else {
                                bundled_glyph("play", 13., row_hex).into_any_element()
                            })
                    }))
            }

            // 02:28–02:45: Top 3 Countdown with CoverGrid mosaic zoom!
            Slide::TopSong3 | Slide::TopSong2 | Slide::TopSong => {
                let (rank_idx, rank_label, full_bleed) = match slide {
                    Slide::TopSong3 => (2, "N.º 3", false),
                    Slide::TopSong2 => (1, "N.º 2", true),
                    _ => (0, "Tu top canción", true),
                };
                if let Some(song) = self.report.top_tracks.get(rank_idx) {
                    let target_cover = self.cover(song.item.artwork_url.as_deref(), cx);
                    let mosaic = self.track_covers(15, cx);
                    media::cover_grid_reveal(
                        rank_label,
                        song,
                        target_cover,
                        &mosaic,
                        t,
                        width,
                        frame_height,
                        full_bleed,
                    )
                } else {
                    column()
                }
            }

            // 02:46–02:51: Top Tracks with descending covers & play/pause per track.
            Slide::TopTracks => {
                let covers = self.track_covers(5, cx);
                media::top_tracks_slide(
                    &self.report.top_tracks,
                    &covers,
                    active.0,
                    playing_song,
                    is_playing,
                    t,
                    width,
                    cx,
                )
            }

            // 03:14–03:24: Interactive Record Crate ("2026" -> #5 -> #4 -> #3 -> #2 -> #1).
            Slide::Albums => {
                let covers = self.album_covers(5, cx);
                media::album_crate(
                    self.report.period.year(),
                    self.report.totals.distinct_albums,
                    &self.report.top_albums,
                    &covers,
                    &self.crate_state,
                    now,
                    motion_on,
                    width,
                    frame_height,
                    cx,
                )
            }

            // 03:26–03:27: Overlapping 5-cover Top Albums collage + lavender list.
            Slide::TopAlbums => {
                let covers = self.album_covers(5, cx);
                media::top_albums_collage(
                    &self.report.top_albums,
                    &covers,
                    playing_song,
                    is_playing,
                    t,
                    width,
                    cx,
                )
            }

            // 03:31–03:37: Atmospheric Music Place reveal with floating song chips.
            Slide::MusicPlace => {
                let covers = self.track_covers(2, cx);
                summary::music_place_slide(&self.report, &covers, t, width)
            }

            // 03:48–03:53: Artists Tease with peeking holographic foil pack rising at bottom.
            Slide::ArtistsTease => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_between()
                .child(div().h(px(12.)))
                .child(
                    column()
                        .child(rise(
                            TypeRole::Headline
                                .apply(div(), width)
                                .text_size(px(27.))
                                .line_height(px(31.))
                                .text_color(ink)
                                .child(copy.title),
                            title_in,
                        ))
                        .children(copy.detail.map(|detail| {
                            TypeRole::Body
                                .apply(div(), width)
                                .text_color(ink)
                                .opacity(detail_in)
                                .child(detail)
                        })),
                )
                .child(cards::peeking_foil_pack(
                    self.report.period.year(),
                    None,
                    t,
                    width,
                )),

            // 03:54–04:12: Full Interactive Holographic Foil Pack + 5-Card 3D-Flip Collectible Deck!
            Slide::ArtistPack => {
                let artist_covers = self.artist_covers(5, cx);
                let song_covers = self.artist_song_covers(5, cx);
                cards::artist_pack_view(
                    self.report.period.year(),
                    &self.report.top_artists,
                    &artist_covers,
                    &song_covers,
                    effect_image,
                    &self.pack_state,
                    now,
                    motion_on,
                    width,
                    frame_height,
                    cx,
                )
            }

            // 04:13–04:19: Top Artists Horizontal Carousel (Overview + N.º 1..5 Trading Cards).
            Slide::TopArtists => {
                let artist_covers = self.artist_covers(5, cx);
                let song_covers = self.artist_song_covers(5, cx);
                cards::top_artists_carousel(
                    self.report.period.year(),
                    &self.report.top_artists,
                    &artist_covers,
                    &song_covers,
                    None,
                    self.artists_page,
                    playing_song,
                    is_playing,
                    t,
                    width,
                    frame_height,
                    cx,
                )
            }

            // 04:44–04:53: RadialWarp Bonus Highlight Card.
            Slide::Bonus => {
                let cover = self
                    .report
                    .highlights
                    .most_repeated
                    .as_ref()
                    .and_then(|(track, _)| self.cover(track.artwork_url.as_deref(), cx))
                    .or_else(|| {
                        self.report
                            .top_tracks
                            .first()
                            .and_then(|t| self.cover(t.item.artwork_url.as_deref(), cx))
                    });
                summary::bonus_slide(&self.report, cover, t, width)
            }

            // 04:54–05:01: "2026" -> "Uf, qué año" finale tease.
            Slide::FinaleTease => summary::finale_tease_slide(self.report.period.year(), t, width),

            // 05:02–05:07: 3-Card Share Poster Carousel!
            Slide::Summary => {
                let hero =
                    self.report
                        .top_artists
                        .first()
                        .and_then(|a| {
                            let url = a.item.artwork_url.as_deref().or_else(|| {
                                a.preview.as_ref().and_then(|t| t.artwork_url.as_deref())
                            });
                            self.cover(url, cx)
                        })
                        .or_else(|| {
                            self.report
                                .top_tracks
                                .first()
                                .and_then(|t| self.cover(t.item.artwork_url.as_deref(), cx))
                        });
                let highlight_covers = vec![
                    hero.clone(),
                    self.report
                        .top_tracks
                        .first()
                        .and_then(|t| self.cover(t.item.artwork_url.as_deref(), cx)),
                    self.report.top_albums.first().and_then(|a| {
                        let url =
                            a.item.artwork_url.as_deref().or_else(|| {
                                a.preview.as_ref().and_then(|t| t.artwork_url.as_deref())
                            });
                        self.cover(url, cx)
                    }),
                ];
                summary::summary_carousel(
                    &self.report,
                    hero,
                    &highlight_covers,
                    effect_image,
                    self.summary_page,
                    t,
                    width,
                    frame_height,
                    cx,
                )
            }

            // Tease slides (MinutesTease, AgeTease, GenreCount, SongsTease, MusicPlaceTease)
            _ => {
                let (fit, box_size) = self.headline_fit(&copy.title, width, cx);
                let mut headline = div()
                    .relative()
                    .w(box_size.width)
                    .py(px(HEADLINE_PAD.0))
                    .px(px(HEADLINE_PAD.1));
                if let Some(image) = headline_glow {
                    headline = headline.child(glow::backdrop(image, HEADLINE_GLOW));
                    if let Some(texture) = self.texture.clone() {
                        headline = headline.child(glow::grain_clip(texture, HEADLINE_GLOW.radius));
                    }
                }
                column()
                    .child(rise(
                        headline.child(
                            TypeRole::Headline
                                .apply(div(), width)
                                .w_full()
                                .relative()
                                .text_size(fit.size)
                                .line_height(fit.size * HEADLINE_LEADING)
                                .text_color(ink)
                                .child(copy.title),
                        ),
                        title_in,
                    ))
                    .children(copy.number.map(|number| {
                        rise(
                            TypeRole::Display
                                .apply(div(), width)
                                .text_color(ink)
                                .child(number),
                            phase(t, (motion::TITLE.0 + 0.08, motion::TITLE.1)),
                        )
                    }))
                    .children(copy.detail.map(|detail| {
                        TypeRole::Body
                            .apply(div(), width)
                            .w(relative(0.86))
                            .text_color(ink)
                            .opacity(detail_in)
                            .child(detail)
                    }))
            }
        }
    }
}

/// A cover box of the given size; without an image it is the dark placeholder.
pub(super) fn art(image: Option<Arc<Image>>, width: Pixels, height: Pixels, radius: Pixels) -> Div {
    let frame = div()
        .w(width)
        .h(height)
        .flex_shrink_0()
        .rounded(radius)
        .overflow_hidden()
        .bg(rgb(0x2a2a2a));
    match image {
        Some(image) => frame.child(
            img(image)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(radius),
        ),
        None => frame,
    }
}

/// Fades an element in while it rises into place.
fn rise(element: Div, p: f32) -> Div {
    element.relative().top(px(14. * (1. - p))).opacity(p)
}

impl Render for WrappedStory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let motion = self.motion && !cx.reduce_motion();
        let mut elapsed = now.duration_since(self.since);
        if self.current() == Slide::Loading && (!motion || elapsed >= loader::DURATION) {
            self.reveal(1, now, window);
            elapsed = Duration::ZERO;
        }
        // Intro automatically flows into FirstSong once its date roll finishes (01:09 -> 01:10).
        if let Some(auto_after) = self.current().auto_advance() {
            if motion
                && self.drawer.is_none()
                && elapsed.as_secs_f32() >= auto_after
                && self.index + 1 < self.sequence.len()
            {
                self.reveal(self.index + 1, now, window);
                elapsed = Duration::ZERO;
            }
        }
        if self.leaving.as_ref().is_some_and(|leaving| {
            !motion || now.duration_since(leaving.since).as_secs_f32() >= PAGE
        }) {
            self.retire_leaving(window);
        }
        let slide = self.current();
        let t = if motion {
            elapsed.as_secs_f32()
        } else {
            SETTLED
        };
        let active = self.active(now);
        let timer = slide.timer(&self.report);
        let phone = crate::ui::mobile_layout();
        let area = window.viewport_size();
        let frame_height = if phone {
            area.height
        } else {
            (area.height - px(32.)).max(px(1.))
        };
        let frame_width = if phone {
            area.width
        } else {
            (frame_height * PORTRAIT).max(px(300.)).min(area.width)
        };
        let safe = if phone {
            window.insets().safe_area
        } else {
            Edges::all(px(0.))
        };
        let (native_top, native_bottom) = if phone { crate::safe_area() } else { (0., 0.) };
        let top = safe.top.max(px(native_top));
        let bottom = safe.bottom.max(px(native_bottom));
        let margin = if frame_width < px(360.) {
            px(12.)
        } else {
            px(18.)
        };
        let clean_width = (frame_width - (margin * 2.) - safe.left - safe.right).max(px(1.));
        let rows = slide.rows(&self.report);
        let preview = self.active_preview(active.0);
        if !self.muted && !self.paused_by_user && self.drawer.is_none() && slide != Slide::Loading {
            if let Some(track) = preview
                .as_ref()
                .filter(|track| self.sounding.as_ref() != Some(&track.id))
            {
                self.sounding = Some(track.id.clone());
                self.tell_app(format!("wrapped-song:{}", track.id), cx);
            }
        }
        let (playing_song_id, player_playing) = self.playback_status(cx);
        let is_playing = player_playing && !self.muted && !self.paused_by_user;
        let animated_eq = motion && preview.is_some() && is_playing;

        let interactive_anim = (slide == Slide::Albums
            && now
                .duration_since(self.crate_state.changed_at)
                .as_secs_f32()
                < motion::CRATE_SETTLE + 0.05)
            || (slide == Slide::ArtistPack && self.pack_state.is_animating(now));
        // The entrance finishes even in an unfocused window; only continuous loops pause there.
        let entering = self.leaving.is_some()
            || interactive_anim
            || t < timer + motion::FOOTER + 0.25
            || (slide == Slide::FirstSong && !self.navigated && t < 3.5);
        let looping = slide == Slide::Loading
            || slide == Slide::MusicPlace
            || !rows.is_empty()
            || animated_eq
            || (slide == Slide::FirstSong && !self.navigated);
        if motion && window.is_visible() && (entering || looping && window.is_window_active()) {
            window.request_animation_frame();
        }
        let foil = slide == Slide::ArtistPack;
        let sleeve = foil_preview::dimensions(frame_width, frame_height);
        let selection = slide.effect().map(|effect| {
            (
                effect,
                if effect == Effect::Foil {
                    sleeve
                } else {
                    size(frame_width, frame_height)
                },
            )
        });
        let image = self.effects.draw(selection, motion, self.tilt, window, cx);
        let bloom = phase(t, motion::FIELD);
        let radius = if phone { px(0.) } else { FRAME_RADIUS };
        let field = |image: Arc<RenderImage>, p: f32| {
            img(image)
                .absolute()
                .inset_0()
                .size_full()
                .opacity(p)
                .object_fit(ObjectFit::Fill)
                .rounded(radius)
        };

        let is_interactive_slide = matches!(
            slide,
            Slide::Albums | Slide::ArtistPack | Slide::TopArtists | Slide::Summary
        );
        let body = if slide == Slide::Loading {
            let percent = loader::progress(elapsed);
            div()
                .id("wrapped-loader")
                .role(Role::ProgressIndicator)
                .aria_label("Cargando Wrapped")
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(100.)
                .aria_numeric_value(f64::from(percent))
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .pt(top.max(frame_height * 0.067))
                .child(match &self.glyphs {
                    Some(art) => {
                        loader::paint(art.clone(), percent, frame_width.min(frame_height * 0.85))
                            .into_any_element()
                    }
                    None => TypeRole::Display
                        .apply(div(), frame_width)
                        .text_color(slide.palette().ink())
                        .child("0%")
                        .into_any_element(),
                })
                .into_any_element()
        } else {
            let headline_glow = if tease_headline(slide) {
                let title = slide.copy(&self.report).title;
                let (_, box_size) = self.headline_fit(&title, clean_width, cx);
                Some(self.glow.image(box_size, HEADLINE_GLOW, window))
            } else {
                None
            };
            let (enter_alpha, enter_dy) = motion::layer_enter(t);
            let content = div()
                .id("wrapped-slide-content")
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .justify_center()
                .items_center()
                .gap_2()
                .text_center()
                .when(!is_interactive_slide, |el| {
                    el.cursor_pointer().on_click(cx.listener(
                        |story, event: &ClickEvent, window, cx| {
                            if event.standard_click() && story.current() != Slide::Summary {
                                story.perform(StoryAction::Next, window, cx);
                            }
                        },
                    ))
                })
                .when(slide == Slide::Intro, |el| el.justify_start())
                .child(
                    self.body(
                        slide,
                        t,
                        now,
                        motion,
                        active,
                        playing_song_id.as_deref(),
                        is_playing,
                        image.clone(),
                        clean_width,
                        frame_width,
                        frame_height,
                        headline_glow,
                        cx,
                    )
                    .relative()
                    .top(px(enter_dy))
                    .opacity(enter_alpha),
                );
            let share_label = if slide == Slide::Summary {
                "Compartir"
            } else {
                "Compartir esta historia"
            };
            div()
                .size_full()
                .pt(top + margin)
                .pb(bottom + margin)
                .pl(safe.left + margin)
                .pr(safe.right + margin)
                .child(StoryChrome {
                    story: cx.weak_entity(),
                    top20: slide.has_top20(),
                    shareable: slide.shareable(),
                    share_label,
                    track: preview.map(|track| (track.title.into(), track.artist.into())),
                    playing: is_playing,
                    equalizer: equalizer(elapsed, animated_eq),
                    elapsed,
                    muted: self.muted,
                    first: self.index == 1,
                    last: slide == Slide::Summary,
                    copied: self.copied,
                    timer: (t < timer).then(|| t / timer),
                    reveal: phase(t, (timer, motion::FOOTER)),
                    body: content.into_any_element(),
                })
                .into_any_element()
        };

        // The page pushed away keeps its final state and its last field frame.
        let leaving = self.leaving.as_ref().map(|leaving| {
            let since = now.duration_since(leaving.since).as_secs_f32();
            let p = motion::page(since / PAGE);
            let shift = frame_height * p;
            let body = self.body(
                leaving.slide,
                SETTLED,
                now,
                false,
                (leaving.active, SETTLED),
                playing_song_id.as_deref(),
                false,
                leaving.image.clone(),
                clean_width,
                frame_width,
                frame_height,
                leaving.glow.clone(),
                cx,
            );
            div()
                .id("wrapped-leaving")
                .absolute()
                .left_0()
                .top(if leaving.forward { -shift } else { shift })
                .w(frame_width)
                .h(frame_height)
                .overflow_hidden()
                .bg(SURFACE)
                .occlude()
                .children(
                    leaving
                        .image
                        .clone()
                        .filter(|_| leaving.slide != Slide::ArtistPack)
                        .map(|image| field(image, 1.)),
                )
                .child(
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .pt(top + margin)
                        .pb(bottom + margin)
                        .pl(safe.left + margin)
                        .pr(safe.right + margin)
                        .child(div().h(CONTROL))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .justify_center()
                                .items_center()
                                .text_center()
                                .child(body),
                        )
                        .child(div().h(footer_height(window))),
                )
        });

        div()
            .id("wrapped-story")
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .track_focus(&self.focus)
            .tab_group()
            .bg(rgb(0x090909))
            .on_key_down(cx.listener(|story, event: &KeyDownEvent, window, cx| {
                if let Some(action) = input::shortcut(event, story.focus.is_focused(window)) {
                    story.perform(action, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_scroll(cx.listener(|story, event: &ScrollEvent, window, cx| {
                if story.drawer.is_some() {
                    // The open drawer owns the gesture; the page must not turn beneath it.
                    cx.stop_propagation();
                    return;
                }
                if let Some(action) = story.scroll.turn(event, Instant::now()) {
                    story.perform(action, window, cx);
                } else if story.current() == Slide::ArtistPack
                    && event.source == ScrollSource::Touch
                    && event.touch_phase == TouchPhase::Moved
                {
                    let delta = event.delta.pixel_delta(px(16.));
                    if delta.x.abs() > delta.y.abs() {
                        let (x, y) = story.tilt.axes();
                        story.tilt_to(
                            Tilt::new(x + f32::from(delta.x) / 95., y + f32::from(delta.y) / 95.),
                            cx,
                        );
                    }
                }
                cx.stop_propagation();
            }))
            .when(foil, |root| {
                root.on_mouse_move(
                    cx.listener(move |story, event: &MouseMoveEvent, window, cx| {
                        let viewport = window.viewport_size();
                        let dx = (event.position.x - viewport.width * 0.5) / (sleeve.width * 0.5);
                        let dy =
                            (event.position.y - viewport.height * 0.555) / (sleeve.height * 0.5);
                        story.tilt_to(Tilt::new(dx, dy), cx);
                    }),
                )
            })
            .child(
                div()
                    .id("wrapped-frame")
                    .relative()
                    .w(frame_width)
                    .h(frame_height)
                    .overflow_hidden()
                    .bg(SURFACE)
                    .when(!phone, |f| {
                        f.rounded(FRAME_RADIUS)
                            .border(hairline(window.scale_factor()))
                            .border_color(rgba(0xffffff22))
                    })
                    .children(image.filter(|_| !foil).map(|image| field(image, bloom)))
                    .children(
                        self.texture
                            .as_ref()
                            .map(|texture| grain::overlay(texture.clone())),
                    )
                    .child(body)
                    .children(leaving)
                    .when(slide == Slide::Loading, |frame| {
                        frame.on_click(cx.listener(|story, event: &ClickEvent, window, cx| {
                            if event.standard_click() {
                                story.perform(StoryAction::Next, window, cx);
                            }
                        }))
                    }),
            )
    }
}
