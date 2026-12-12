use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{component::button::{Button, ButtonCustomVariant, ButtonVariants}, prelude::*, *};
use image::{Frame, RgbaImage};
use smallvec::smallvec;
use surco_core::{ArtistRef, Track};
use surco_engine::wrapped::{artist_key, Ranked, WrappedReport};

use crate::{host::SurcoApp, icons::bundled_glyph};

use super::{
    components::{
        cards::{self, DragSurface, PackAction, PackState},
        chrome::{control, equalizer, footer_height, StoryChrome},
        foil_preview,
        media::{self, CrateState},
        summary, swipe_hint,
    },
    fx::{
        demo_art::{self, CoverArt},
        grain, loader, text_art, Effect, Effects, Tilt,
    },
    input::{self, PageScroll},
    motion::{self, phase, PAGE},
    share_card,
    slides::{self, grouped, Slide, SlideCopy},
    text_fit::{Fit, FitCache},
    tokens::{hairline, SlidePalette, TypeRole, CONTROL, FRAME_RADIUS, PILL_RADIUS, SURFACE, WHITE},
};

/// The preview is shown at about 70% of the story height, so this keeps it sharp without the full card.
const PREVIEW_SIZE: (u32, u32) = (720, 1280);

pub(super) const PORTRAIT: f32 = 384. / 848.;
/// Seconds into a slide that render it fully revealed: the leaving page, reduced motion.
const SETTLED: f32 = 1.0e6;
/// Seconds into the first song before the swipe demo starts.
const HINT_AT: f32 = 2.6;
const HEADLINE_PAD: (f32, f32) = (10., 18.); // (vertical, horizontal), logical px
const HEADLINE_SIZES: (f32, f32, f32) = (16., 22., 0.5); // min, max, step (~20-22 pt like video)
const HEADLINE_LINES: u8 = 2;
const HEADLINE_LEADING: f32 = 28.7 / 24.;

/// The slide being pushed off screen, frozen on its last field frame.
struct Leaving {
    slide: Slide,
    since: Instant,
    image: Option<Arc<RenderImage>>,
    forward: bool,
    active: usize,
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
    SaveImage,
    CopyText,
    CloseShare,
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
            Self::SaveImage => "wrapped-share-save",
            Self::CopyText => "wrapped-share-copy",
            Self::CloseShare => "wrapped-share-close",
        }
    }
}

pub(super) struct StoryClosed;

/// The desktop share sheet: the finished card (PNG bytes to save) and a downscaled preview.
struct ShareSheet {
    png: Arc<[u8]>,
    preview: Arc<RenderImage>,
}

/// The share text: the slide's copy, then the year.
fn share_text(copy: &SlideCopy, year: u16) -> String {
    [
        Some(copy.title.clone()),
        copy.number.clone(),
        copy.detail.clone(),
        Some(format!("Surco Wrapped {year}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n")
}

/// Pictures when the home folder has it, otherwise the home folder itself.
fn save_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    let pictures = home.join("Pictures");
    if pictures.is_dir() {
        pictures
    } else {
        home
    }
}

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
    /// True while the card is being rendered for a share.
    preparing: bool,
    share_sheet: Option<ShareSheet>,
    focus: FocusHandle,
    return_focus: FocusHandle,
    scroll: PageScroll,
    texture: Option<Arc<RenderImage>>,
    glyphs: Option<Arc<loader::LoaderArt>>,
    pub(super) effects: Effects,
    tilt: Tilt,
    leaving: Option<Leaving>,
    fit: FitCache,
    /// A row the listener tapped on a list slide, which stops the automatic cycle.
    picked: Option<(usize, Instant)>,
    crate_state: CrateState,
    pack_state: PackState,
    drag_start: Option<(DragSurface, Point<Pixels>)>,
    drag_delta: Point<Pixels>,
    drag_released_at: Option<Instant>,
    artists_page: usize,
    carousel_snap: Option<(isize, Pixels, Instant)>,
    artists_flipped: bool,
    artists_flip_at: Instant,
    summary_page: usize,
    drawer: Option<Drawer>,
    _window_observers: [Subscription; 2],
}

impl EventEmitter<StoryClosed> for WrappedStory {}

impl WrappedStory {
    pub(super) fn new(
        report: WrappedReport,
        chapter: Option<Slide>,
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
            story.retire_leaving(window);
            story.close_share(window);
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
        let sequence = Slide::sequence(&report);
        let index = chapter.and_then(|chapter| sequence.iter().position(|slide| *slide == chapter))
            .unwrap_or(0);
        Self {
            sequence,
            app,
            report,
            index,
            since: now,
            motion,
            muted: false,
            paused_by_user: false,
            navigated: index > 2,
            copied: false,
            preparing: false,
            share_sheet: None,
            focus,
            return_focus,
            scroll: PageScroll::default(),
            texture: None,
            glyphs: None,
            effects: Effects::default(),
            tilt: Tilt::default(),
            leaving: None,
            fit: FitCache::default(),
            picked: None,
            sounding: None,
            crate_state: CrateState::new(now),
            pack_state: PackState::default(),
            drag_start: None,
            drag_delta: point(px(0.), px(0.)),
            drag_released_at: None,
            artists_page: 0,
            carousel_snap: None,
            artists_flipped: false,
            artists_flip_at: now - Duration::from_secs(10),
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

    /// A decoded cover once the engine has downloaded it, or procedural art for `demo:` items.
    fn cover_art(
        &self,
        url: Option<&str>,
        demo_key: &str,
        avatar: bool,
        cx: &mut Context<Self>,
    ) -> Option<CoverArt> {
        let loaded = self.app.update(cx, |app, _| app.cover(url)).ok().flatten();
        if let Some(image) = loaded {
            return Some(CoverArt::Loaded(image));
        }
        if demo_key.starts_with("demo:") {
            return Some(CoverArt::Procedural(if avatar {
                demo_art::demo_avatar(demo_key)
            } else {
                demo_art::demo_cover(demo_key)
            }));
        }
        None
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
                forward: index > self.index,
                active,
            });
        } else if let Some(image) = image {
            let _ = window.drop_image(image);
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
        self.drag_start = None;
        self.drag_delta = point(px(0.), px(0.));
        self.drag_released_at = None;
        self.carousel_snap = None;
        if self.sequence[index] == Slide::Albums {
            self.crate_state = CrateState::new(now);
        } else if self.sequence[index] == Slide::TopArtists {
            self.artists_page = 0;
            self.artists_flipped = false;
        } else if self.sequence[index] == Slide::Summary {
            self.summary_page = 0;
        }
    }

    fn retire_leaving(&mut self, window: &mut Window) {
        if let Some(image) = self.leaving.take().and_then(|leaving| leaving.image) {
            let _ = window.drop_image(image);
        }
    }

    /// The fitted headline and box size for a tease slide's title at this frame width.
    fn headline_fit(&self, title: &str, width: Pixels, cx: &App) -> (Fit, Size<Pixels>) {
        let box_width = width * 0.90;
        let text_width = (box_width - px(HEADLINE_PAD.1 * 2.)).max(px(60.));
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

    pub(super) fn crate_drag_start(&mut self, x: f32, cx: &mut Context<Self>) -> bool {
        if self.current() != Slide::Albums || self.drawer.is_some() {
            return false;
        }
        self.crate_state.begin_drag(x);
        cx.notify();
        true
    }

    pub(super) fn crate_drag_move(&mut self, x: f32, cx: &mut Context<Self>) -> bool {
        if self.crate_state.move_drag(x) {
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(super) fn crate_drag_end(&mut self, x: f32, scale: f32, cx: &mut Context<Self>) -> bool {
        if !self.crate_state.dragging() {
            return false;
        }
        let count = self.report.top_albums.len().min(5);
        if self.crate_state.end_drag(count, x, scale, Instant::now()) {
            self.paused_by_user = false;
        }
        cx.notify();
        true
    }

    pub(super) fn crate_drag_cancel(&mut self, cx: &mut Context<Self>) -> bool {
        if self.crate_state.cancel_drag(Instant::now()) {
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(super) fn flip_artists_card(&mut self, cx: &mut Context<Self>) {
        self.artists_flipped = !self.artists_flipped;
        self.artists_flip_at = Instant::now();
        cx.notify();
    }

    pub(super) fn start_drag(
        &mut self,
        surface: DragSurface,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let valid = match surface {
            DragSurface::Sleeve => self.current() == Slide::ArtistPack && !self.pack_state.opened,
            DragSurface::Stack => self.current() == Slide::ArtistPack
                && self.pack_state.opened
                && !self.pack_ripping(cx),
            DragSurface::Ranking | DragSurface::ArtistCard => {
                self.current() == Slide::TopArtists
            }
            DragSurface::Summary => self.current() == Slide::Summary,
        };
        if !valid || self.drawer.is_some() || self.drag_start.is_some() {
            return false;
        }
        self.drag_start = Some((surface, at));
        self.drag_delta = point(px(0.), px(0.));
        self.drag_released_at = None;
        cx.notify();
        true
    }

    pub(super) fn move_drag(
        &mut self,
        surface: DragSurface,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((held, start)) = self.drag_start else {
            return false;
        };
        if surface != held {
            return false;
        }
        let delta = at - start;
        self.drag_delta = if surface == DragSurface::Sleeve {
            delta
        } else {
            point(delta.x.clamp(px(-235.), px(235.)), delta.y.clamp(px(-90.), px(90.)))
        };
        cx.notify();
        true
    }

    pub(super) fn end_drag(
        &mut self,
        surface: DragSurface,
        at: Option<Point<Pixels>>,
        surface_width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((held, start)) = self.drag_start else {
            return false;
        };
        if surface != held {
            return false;
        }
        self.drag_start = None;
        let now = Instant::now();
        self.drag_released_at = Some(now);
        cx.notify();
        let Some(at) = at else {
            return true;
        };
        let delta = at - start;
        let (dx, dy) = (delta.x.abs(), delta.y.abs());
        let tap = dx < px(8.) && dy < px(8.);
        let horizontal = dx >= px(40.) && dx > dy * 1.25;
        let vertical = dy >= px(50.) && dy > dx * 1.25;
        match surface {
            DragSurface::Sleeve => {
                self.drag_delta = delta;
                let tear = cards::sleeve_tear(delta, surface_width);
                if tap || tear.abs() >= 0.58 {
                    self.rip_pack(now, if tap { 0. } else { tear });
                } else if vertical && delta.y > px(0.) {
                    self.perform(StoryAction::Previous, window, cx);
                }
            }
            DragSurface::Stack if tap => self.flip_pack_card(cx),
            DragSurface::Stack if horizontal && delta.x > px(0.) => {
                let count = self.report.top_artists.len().min(5);
                if self
                    .pack_state
                    .deal(count, true, f32::from(self.drag_delta.x), now)
                {
                    self.drag_delta = point(px(0.), px(0.));
                    self.paused_by_user = false;
                }
            }
            DragSurface::ArtistCard if tap => self.flip_artists_card(cx),
            DragSurface::Ranking | DragSurface::ArtistCard if horizontal => {
                let next = self.artists_page.saturating_add_signed(if delta.x < px(0.) {
                    1
                } else {
                    -1
                });
                self.set_artists_page(next, self.drag_delta.x, cx);
            }
            DragSurface::Summary if horizontal => {
                let direction = if delta.x < px(0.) { 1 } else { -1 };
                let next = self.summary_page.saturating_add_signed(direction);
                self.set_summary_page(next, self.drag_delta.x, cx);
            }
            _ if vertical => {
                let action = if delta.y < px(0.) {
                    StoryAction::Next
                } else {
                    StoryAction::Previous
                };
                self.perform(action, window, cx);
            }
            DragSurface::Ranking | DragSurface::Summary if tap => return false,
            _ => {}
        }
        true
    }

    fn drag_offset(&self, now: Instant, motion: bool) -> Point<Pixels> {
        let visible = self.drag_released_at.map_or(1.0, |released| {
            if motion {
                1.0 - motion::ease_out(now.duration_since(released).as_secs_f32() / 0.21)
            } else {
                0.0
            }
        });
        point(self.drag_delta.x * visible, self.drag_delta.y * visible)
    }

    fn rip_pack(&mut self, now: Instant, tear: f32) {
        if self.pack_state.rip(now, tear) {
            self.paused_by_user = false;
        }
    }

    fn pack_ripping(&self, cx: &App) -> bool {
        self.motion && !cx.reduce_motion() && self.pack_state.last_action.is_some_and(|(action, at)| {
            matches!(action, PackAction::Rip { .. }) && at.elapsed().as_secs_f32() < motion::PACK_RIP
        })
    }

    pub(super) fn flip_pack_card(&mut self, cx: &mut Context<Self>) {
        if self.pack_ripping(cx) {
            return;
        }
        self.pack_state.flip(Instant::now());
        cx.notify();
    }

    pub(super) fn turn_pack(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.pack_ripping(cx) {
            return;
        }
        let count = self.report.top_artists.len().min(5);
        if self.pack_state.turn(count, forward, Instant::now()) {
            self.paused_by_user = false;
            cx.notify();
        }
    }

    pub(super) fn turn_artists_page(&mut self, forward: bool, cx: &mut Context<Self>) {
        let next = self.artists_page.saturating_add_signed(if forward { 1 } else { -1 });
        self.set_artists_page(next, px(0.), cx);
    }

    pub(super) fn set_artists_page(&mut self, page: usize, released: Pixels, cx: &mut Context<Self>) {
        let page = page.min(self.report.top_artists.len().min(5));
        if page == self.artists_page {
            return;
        }
        let delta = page as isize - self.artists_page as isize;
        self.carousel_snap = Some((delta, released, Instant::now()));
        self.drag_delta = point(px(0.), px(0.));
        self.artists_page = page;
        self.artists_flipped = false;
        self.artists_flip_at = Instant::now() - Duration::from_secs(1);
        cx.notify();
    }

    fn carousel_offset(&self, now: Instant, motion: bool) -> (f32, Pixels) {
        let drag = self.drag_offset(now, motion).x;
        if let Some((pages, released, at)) = self.carousel_snap.filter(|_| motion) {
            let progress = motion::ease_out(
                now.duration_since(at).as_secs_f32() / motion::CAROUSEL_SETTLE,
            );
            return (pages as f32 * (1. - progress), released * (1. - progress) + drag);
        }
        (0., drag)
    }

    pub(super) fn turn_summary_page(&mut self, forward: bool, cx: &mut Context<Self>) {
        let next = self.summary_page.saturating_add_signed(if forward { 1 } else { -1 });
        self.set_summary_page(next, px(0.), cx);
    }

    pub(super) fn set_summary_page(&mut self, page: usize, released: Pixels, cx: &mut Context<Self>) {
        let page = page.min(2);
        if page == self.summary_page {
            return;
        }
        let delta = page as isize - self.summary_page as isize;
        self.carousel_snap = Some((delta, released, Instant::now()));
        self.drag_delta = point(px(0.), px(0.));
        self.summary_page = page;
        cx.notify();
    }

    /// The thermal field on screen, for the drawer's glow.
    pub(crate) fn field_image(&self) -> Option<Arc<RenderImage>> {
        self.effects.current()
    }

    /// Resolves the preview track that should currently play for this slide & interactive sub-state.
    fn active_preview(&self, active_row: usize, cx: &App) -> Option<Track> {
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
                if self.pack_state.opened && !self.pack_ripping(cx) {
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
        // While the share sheet is open, only its own buttons and Escape act.
        if self.share_sheet.is_some() {
            match action {
                StoryAction::Close | StoryAction::CloseShare => self.close_share(window),
                StoryAction::SaveImage => self.save_share(window, cx),
                StoryAction::CopyText => self.copy_share_text(window, cx),
                _ => {}
            }
            cx.notify();
            return;
        }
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
                    if let Some(track) = self.active_preview(active, cx) {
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
                    if let Some(track) = self.active_preview(active, cx) {
                        self.sounding = Some(track.id.clone());
                        self.tell_app(format!("wrapped-song:{}", track.id), cx);
                    } else {
                        self.tell_app("wrapped-resume".into(), cx);
                    }
                }
            }
            // Only the share sheet uses these; see the gate at the top.
            StoryAction::SaveImage | StoryAction::CopyText | StoryAction::CloseShare => {}
            StoryAction::Share => {
                if !self.preparing {
                    self.preparing = true;
                    let slide = self.current();
                    let copy = slide.copy(&self.report);
                    let year = self.report.period.year();
                    let accent = slide.palette().hex();
                    let text = share_text(&copy, year);
                    let rendering = cx.background_executor().spawn(async move {
                        let png = share_card::render(slide, &copy, year, accent)?;
                        let mut preview = image::load_from_memory(&png)
                            .ok()?
                            .thumbnail(PREVIEW_SIZE.0, PREVIEW_SIZE.1)
                            .into_rgba8();
                        // GPUI images are BGRA.
                        preview.chunks_exact_mut(4).for_each(|pixel| pixel.swap(0, 2));
                        Some((png, preview))
                    });
                    cx.spawn_in(window, async move |story, cx| {
                        let rendered = rendering.await;
                        let _ = story.update_in(cx, |story, window, cx| {
                            story.finish_share(rendered, text, window, cx)
                        });
                    })
                    .detach();
                }
            }
        }
        cx.notify();
    }

    /// Hands the card to the phone's share sheet; on the desktop it opens the in-story sheet.
    /// Without a card (rendering failed), the text goes to the share sheet or the clipboard.
    fn finish_share(
        &mut self,
        rendered: Option<(Vec<u8>, RgbaImage)>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preparing = false;
        match rendered {
            Some((png, preview)) => {
                if !crate::share_image(&png) {
                    self.close_share(window);
                    self.share_sheet = Some(ShareSheet {
                        png: png.into(),
                        preview: Arc::new(RenderImage::new(smallvec![Frame::new(preview)])),
                    });
                }
            }
            None => {
                if !crate::share(&text) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.copied = true;
                }
            }
        }
        cx.notify();
    }

    fn close_share(&mut self, window: &mut Window) {
        if let Some(sheet) = self.share_sheet.take() {
            let _ = window.drop_image(sheet.preview);
        }
    }

    /// Asks where to save the card, then writes it and reveals the file; cancelling keeps the sheet.
    fn save_share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(png) = self.share_sheet.as_ref().map(|sheet| sheet.png.clone()) else {
            return;
        };
        let name = format!("surco-wrapped-{}.png", self.report.period.year());
        let picked = cx.prompt_for_new_path(&save_dir(), Some(&name));
        cx.spawn_in(window, async move |story, cx| {
            let path = match picked.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    eprintln!("guardar imagen: {error}");
                    return;
                }
            };
            if let Err(error) = std::fs::write(&path, &png[..]) {
                eprintln!("guardar imagen: {error}");
                return;
            }
            let _ = story.update_in(cx, |story, window, cx| {
                cx.reveal_path(&path);
                story.close_share(window);
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_share_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = share_text(&self.current().copy(&self.report), self.report.period.year());
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = true;
        self.close_share(window);
    }

    fn tilt_to(&mut self, tilt: Tilt, cx: &mut Context<Self>) {
        if self.tilt != tilt {
            self.tilt = tilt;
            cx.notify();
        }
    }
}

impl WrappedStory {
    /// Collects decoded or procedural demo album/track covers for mosaic grids and carousels.
    fn track_covers(&self, limit: usize, cx: &mut Context<Self>) -> Vec<Option<CoverArt>> {
        self.report
            .top_tracks
            .iter()
            .take(limit)
            .map(|r| self.cover_art(r.item.artwork_url.as_deref(), &r.item.id, false, cx))
            .collect()
    }

    /// Alternate sleeves from this report, skipping releases that share the same image.
    fn mosaic_covers(&self, target: &Track, cx: &mut Context<Self>) -> Vec<CoverArt> {
        let mut seen = HashSet::new();
        seen.extend(target.artwork_url.as_deref());
        self.report
            .top_albums
            .iter()
            .filter_map(|rank| rank.item.artwork_url.as_deref())
            .chain(
                self.report.top_tracks.iter().filter_map(|rank| rank.item.artwork_url.as_deref()),
            )
            .filter(|url| seen.insert(*url))
            .take(12)
            .filter_map(|url| {
                self.app.update(cx, |app, _| app.cover(Some(url))).ok().flatten()
            })
            .map(CoverArt::Loaded)
            .collect()
    }

    fn album_covers(&self, limit: usize, cx: &mut Context<Self>) -> Vec<Option<CoverArt>> {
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
                self.cover_art(url, &r.item.id, false, cx)
            })
            .collect()
    }

    fn artist_cover(&self, artist: &Ranked<ArtistRef>, cx: &mut Context<Self>) -> Option<CoverArt> {
        let image = self.app.update(cx, |app, _| {
            let state = &app.bridge.state;
            let url = artist.item.artwork_url.as_deref().or_else(|| {
                state.collection.artist_photos.get(&artist_key(&artist.item.name)).map(String::as_str)
            });
            app.artwork.cover(state, url)
        }).ok().flatten();
        CoverArt::from_loaded(image).or_else(|| {
            let track_art = artist.preview.as_ref().and_then(|track| track.artwork_url.as_deref());
            self.cover_art(track_art, &artist.item.id, true, cx)
        })
    }

    fn artist_covers(&self, limit: usize, cx: &mut Context<Self>) -> Vec<Option<CoverArt>> {
        self.report
            .top_artists
            .iter()
            .take(limit)
            .map(|artist| self.artist_cover(artist, cx))
            .collect()
    }

    fn artist_song_covers(&self, limit: usize, cx: &mut Context<Self>) -> Vec<Option<CoverArt>> {
        self.report
            .top_artists
            .iter()
            .take(limit)
            .map(|r| {
                let url = r.preview.as_ref().and_then(|t| t.artwork_url.as_deref());
                let key = r
                    .preview
                    .as_ref()
                    .map(|t| t.id.as_str())
                    .unwrap_or(r.item.id.as_str());
                self.cover_art(url, key, false, cx)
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
        avail_height: Pixels,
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
                let cover = self.cover_art(
                    play.track.artwork_url.as_deref(),
                    &play.track.id,
                    false,
                    cx,
                );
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
                                // Moves only: text faded mid-roll fringes at its edges.
                                .top(px(18. * drift))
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
                let target_side = (width * 0.88).min(avail_height * 0.54);
                let side = target_side * (0.90 + 0.10 * settle);
                let cover = self.cover_art(
                    play.track.artwork_url.as_deref(),
                    &play.track.id,
                    false,
                    cx,
                );
                column()
                    .relative()
                    .child(
                        div()
                            .opacity(settle)
                            .shadow_lg()
                            .child(art(cover, side, side, px(0.))),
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
            }

            // 01:25–01:36: Staged count-up with ~1.25x wide display numeral and soft bloom halo.
            Slide::Minutes => {
                let total_mins = self.report.totals.minutes();
                let count = motion::minutes(t, total_mins);
                let end = motion::minutes_duration(total_mins);
                let summary_in = phase(t, (end + 0.15, 0.40));
                let bloom = if motion_on {
                    motion::minutes_bloom(t, total_mins)
                } else {
                    0.75
                };
                let num_text = grouped(count.value);
                let cap_h = (f32::from(width) * 0.165).clamp(44., 66.) * count.pop;
                let max_w = f32::from(width) * 0.94;
                let numeral: AnyElement = if count.value == total_mins && bloom > 0.05 {
                    let sprite = text_art::wide_minutes_sprite(&num_text, count.ink, bloom);
                    let draw_h = cap_h * 1.48;
                    let draw_w = (draw_h * sprite.aspect * 1.24).min(max_w);
                    let draw_h = draw_w / (sprite.aspect * 1.24);
                    div()
                        .w(px(draw_w))
                        .h(px(draw_h))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(sprite.image.clone())
                                .size_full()
                                .object_fit(ObjectFit::Fill),
                        )
                        .into_any_element()
                } else {
                    // Use quantized tier hex so counting frames reuse 11 cached glyphs (zero atlas churn).
                    let tier_hex = if count.value < 2_000 {
                        0x7fe0c6
                    } else if count.value < 10_000 {
                        0x8e95f7
                    } else {
                        0xc5f06d
                    };
                    div()
                        .py(px(cap_h * 0.24))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(text_art::paint_wide_counter(
                            &num_text, tier_hex, cap_h, max_w,
                        ))
                        .into_any_element()
                };
                column()
                    .child(
                        TypeRole::Body
                            .apply(div(), width)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(17.))
                            .text_color(count.ink)
                            .opacity(count.praise_in * title_in)
                            .child(count.praise),
                    )
                    .child(numeral)
                    .child(
                        TypeRole::Headline
                            .apply(div(), width)
                            .text_size(px(22.))
                            .line_height(px(26.))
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
            // inactive rows stay in the Coral chapter ink with play icon (matching video).
            Slide::TopGenres => {
                let rows = slide.rows(&self.report);
                let rule = hairline(1.);
                let accent = SlidePalette::Coral;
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

            // 02:28–02:45: Top 3 Countdown (TopSong3 ~88% cover; TopSong2/TopSong full-bleed + scrim).
            Slide::TopSong3 | Slide::TopSong2 | Slide::TopSong => {
                let (rank_idx, rank_label, full_bleed) = match slide {
                    Slide::TopSong3 => (2, "N.º 3", false),
                    Slide::TopSong2 => (1, "N.º 2", true),
                    _ => (0, "Tu top canción", true),
                };
                if let Some(song) = self.report.top_tracks.get(rank_idx) {
                    let target_cover = self.cover_art(
                        song.item.artwork_url.as_deref(),
                        &song.item.id,
                        false,
                        cx,
                    );
                    media::song_reveal_body(
                        rank_label,
                        song,
                        target_cover,
                        t,
                        width,
                        avail_height,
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
                    t,
                    slide.timer(&self.report),
                    now,
                    motion_on,
                    width,
                    avail_height,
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
                    avail_height,
                    cx,
                )
            }

            Slide::ArtistsTease => column()
                .child(rise(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(22.))
                        .line_height(px(26.))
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
                    self.drag_offset(now, motion_on),
                    t,
                    now,
                    motion_on,
                    width,
                    avail_height,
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
                    self.artists_page,
                    self.carousel_offset(now, motion_on),
                    self.artists_flipped,
                    self.artists_flip_at,
                    now,
                    motion_on,
                    playing_song,
                    is_playing,
                    t,
                    width,
                    avail_height,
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
                    .and_then(|(track, _)| {
                        self.cover_art(track.artwork_url.as_deref(), &track.id, false, cx)
                    })
                    .or_else(|| {
                        self.report.top_tracks.first().and_then(|t| {
                            self.cover_art(t.item.artwork_url.as_deref(), &t.item.id, false, cx)
                        })
                    });
                summary::bonus_slide(&self.report, cover, t, width)
            }

            // 04:54–05:01: "2026" -> "Uf, qué año" finale tease.
            Slide::FinaleTease => summary::finale_tease_slide(self.report.period.year(), t, width),

            // 05:02–05:07: 3-Card Share Poster Carousel!
            Slide::Summary => {
                let hero = self
                    .report
                    .top_artists
                    .first()
                    .and_then(|artist| self.artist_cover(artist, cx))
                    .or_else(|| {
                        self.report.top_tracks.first().and_then(|t| {
                            self.cover_art(t.item.artwork_url.as_deref(), &t.item.id, false, cx)
                        })
                    });
                let highlight_covers = vec![
                    hero.clone(),
                    self.report.top_tracks.first().and_then(|t| {
                        self.cover_art(t.item.artwork_url.as_deref(), &t.item.id, false, cx)
                    }),
                    self.report.top_albums.first().and_then(|a| {
                        let url = a.item.artwork_url.as_deref().or_else(|| {
                            a.preview.as_ref().and_then(|t| t.artwork_url.as_deref())
                        });
                        self.cover_art(url, &a.item.id, false, cx)
                    }),
                ];
                summary::summary_carousel(
                    &self.report,
                    hero,
                    &highlight_covers,
                    effect_image,
                    self.summary_page,
                    self.carousel_offset(now, motion_on),
                    t,
                    width,
                    avail_height,
                    cx,
                )
            }

            // Tease slides (MinutesTease, AgeTease, GenreCount, SongsTease)
            _ => {
                let (fit, box_size) = self.headline_fit(&copy.title, width, cx);
                let headline = div()
                    .w(box_size.width)
                    .min_h(box_size.height)
                    .py(px(HEADLINE_PAD.0))
                    .px(px(HEADLINE_PAD.1));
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
                            .w(width * 0.84)
                            .text_size(px(14.5))
                            .line_height(px(20.))
                            .text_color(ink)
                            .opacity(detail_in)
                            .child(detail)
                    }))
            }
        }
    }
}

/// A cover box of the given size; uses loaded artwork, procedural demo art, or dark ground.
pub(super) fn art(image: Option<CoverArt>, width: Pixels, height: Pixels, radius: Pixels) -> Div {
    demo_art::paint_cover(image, width, height, radius)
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
        let avail_height =
            (frame_height - top - bottom - (margin * 2.) - CONTROL - footer_height(window))
                .max(px(120.));
        let rows = slide.rows(&self.report);
        let preview = self.active_preview(active.0, cx);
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
        let preview_playing = is_playing && preview.as_ref().is_some_and(|track| {
            playing_song_id.as_deref() == Some(track.id.as_str())
        });
        let animated_eq = motion && preview_playing;

        let interactive_anim = (slide == Slide::Albums
            && (self.crate_state.transitioning(now)
                || (!self.crate_state.interacted && t >= timer)))
            || (slide == Slide::ArtistPack && self.pack_state.is_animating(now))
            || (slide == Slide::TopArtists
                && now.duration_since(self.artists_flip_at).as_secs_f32() < motion::FLIP + 0.06)
            || self.carousel_snap.is_some_and(|(_, _, at)| {
                now.duration_since(at).as_secs_f32() < motion::CAROUSEL_SETTLE
            })
            || self.drag_released_at.is_some_and(|at| now.duration_since(at).as_secs_f32() < 0.21);
        // The entrance finishes even in an unfocused window; only continuous loops pause there.
        let entering = self.leaving.is_some()
            || interactive_anim
            || t < timer + motion::FOOTER + 0.25
            || (slide == Slide::Minutes && t < motion::minutes_duration(self.report.totals.minutes()) + 2.4)
            || (slide == Slide::FirstSong && !self.navigated && t < 3.5);
        let looping = slide == Slide::Loading
            || !rows.is_empty()
            || animated_eq
            || (slide == Slide::FirstSong && !self.navigated)
            || (slide == Slide::ArtistPack && !self.pack_state.opened);
        if motion && window.is_visible() && (entering || looping && window.is_window_active()) {
            window.request_animation_frame();
        }
        let foil = slide == Slide::ArtistPack;
        let foil_visible = foil && (!self.pack_state.opened || self.pack_ripping(cx));
        let sleeve = foil_preview::dimensions(frame_width, frame_height);
        let selection = slide
            .effect()
            .filter(|effect| *effect != Effect::Foil || foil_visible)
            .map(|effect| {
                let effect_size = if effect == Effect::Foil {
                    sleeve
                } else {
                    size(frame_width, frame_height)
                };
                (effect, effect_size)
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
                .when(matches!(slide, Slide::TopSong2 | Slide::TopSong), |el| {
                    el.justify_end().pb(px(18.))
                })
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
                        avail_height,
                        cx,
                    )
                    .relative()
                    .top(px(enter_dy))
                    .opacity(enter_alpha),
                );
            let share_label = if self.preparing {
                "Preparando…"
            } else if slide == Slide::Summary {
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
                    shareable: slide.shareable()
                        && (slide != Slide::ArtistPack
                            || (self.pack_state.opened
                                && self.pack_state.artist_index(self.report.top_artists.len().min(5)) == 0)),
                    share_label,
                    track: preview.map(|track| (track.title.into(), track.artist.into())),
                    playing: preview_playing,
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
                avail_height,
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

        // Full-bleed artwork + scrim for TopSong2 and TopSong (matching video 157.5 s & 163.5 s).
        let full_bleed_song = match slide {
            Slide::TopSong2 => self.report.top_tracks.get(1).map(|s| (1usize, s)),
            Slide::TopSong => self.report.top_tracks.first().map(|s| (0usize, s)),
            _ => None,
        }
        .map(|(_, song)| {
            let cover = self.cover_art(
                song.item.artwork_url.as_deref(),
                &song.item.id,
                false,
                cx,
            );
            media::full_bleed_song_backdrop(cover, frame_width, frame_height, radius)
                .opacity(motion::revealed_song_cover(t))
        });

        // Sweep across the year's sleeves, then push through the ranked song's cover.
        let cover_grid_overlay = match slide {
            Slide::TopSong3 => self.report.top_tracks.get(2).map(|s| (2usize, s)),
            Slide::TopSong2 => self.report.top_tracks.get(1).map(|s| (1usize, s)),
            Slide::TopSong => self.report.top_tracks.first().map(|s| (0usize, s)),
            _ => None,
        }
        .and_then(|(rank_idx, song)| {
            if !motion {
                return None;
            }
            let frame = motion::cover_grid_frame(t, rank_idx)?;
            let target_cover = self.cover_art(
                song.item.artwork_url.as_deref(),
                &song.item.id,
                false,
                cx,
            )?;
            let mosaic = self.mosaic_covers(&song.item, cx);
            Some(media::cover_grid_overlay(
                target_cover,
                &mosaic,
                frame,
                frame_width,
                frame_height,
            ))
        });

        // Until the listener first moves on, the first song teaches the swipe (from 74 s).
        let (hint, hint_lift) = match (slide == Slide::FirstSong && !self.navigated && t > HINT_AT)
            .then(|| swipe_hint::swipe_hint(t - HINT_AT, motion, frame_width, frame_height))
        {
            Some((overlay, lift)) => (Some(overlay), lift),
            None => (None, px(0.)),
        };

        let share_sheet = self.share_sheet.as_ref().map(|sheet| {
            let height = frame_height * 0.7;
            div()
                .id("wrapped-share-sheet")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(0x000000b3))
                .on_click(cx.listener(|story, _: &ClickEvent, window, cx| {
                    story.perform(StoryAction::CloseShare, window, cx);
                }))
                .child(
                    div()
                        .id("wrapped-share-card")
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_6()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            img(sheet.preview.clone())
                                .h(height)
                                .w(height * 9. / 16.)
                                .flex_shrink_0()
                                .rounded(px(12.))
                                .object_fit(ObjectFit::Contain),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(sheet_button(&cx.weak_entity(), StoryAction::SaveImage, "Guardar imagen", true, cx))
                                .child(sheet_button(&cx.weak_entity(), StoryAction::CopyText, "Copiar texto", false, cx))
                                .child(sheet_button(&cx.weak_entity(), StoryAction::CloseShare, "Cerrar", false, cx)),
                        ),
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
                if story.focus.is_focused(window)
                    && !event.is_held
                    && event.keystroke.key == "enter"
                    && story.drawer.is_none()
                {
                    match story.current() {
                        Slide::ArtistPack => {
                            story.flip_pack_card(cx);
                            cx.stop_propagation();
                            return;
                        }
                        Slide::TopArtists if story.artists_page > 0 => {
                            story.flip_artists_card(cx);
                            cx.stop_propagation();
                            return;
                        }
                        _ => {}
                    }
                }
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
                    let action = match (story.current(), action) {
                        (Slide::ArtistPack, StoryAction::PrevItem) => StoryAction::NextItem,
                        (Slide::ArtistPack, StoryAction::NextItem) => StoryAction::PrevItem,
                        (_, action) => action,
                    };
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
            .when(foil_visible, |root| {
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
                    .when(!phone, |f| f.rounded(FRAME_RADIUS))
                    .children(image.filter(|_| !foil).map(|image| field(image, bloom)))
                    .children(
                        self.texture
                            .as_ref()
                            .filter(|_| full_bleed_song.is_none())
                            .map(|texture| grain::overlay(texture.clone())),
                    )
                    .children(full_bleed_song)
                    .children(cover_grid_overlay)
                    .child(div().relative().size_full().top(-hint_lift).child(body))
                    .children(hint)
                    .children(leaving)
                    .when(slide == Slide::Loading, |frame| {
                        frame.on_click(cx.listener(|story, event: &ClickEvent, window, cx| {
                            if event.standard_click() {
                                story.perform(StoryAction::Next, window, cx);
                            }
                        }))
                    }),
            )
            .children(share_sheet)
    }
}

/// A pill of the share sheet: white for the main action, dark glass for the others.
fn sheet_button(
    story: &WeakEntity<WrappedStory>,
    action: StoryAction,
    label: &'static str,
    primary: bool,
    cx: &App,
) -> Button {
    let text = TypeRole::Control
        .apply(div(), px(180.))
        .whitespace_nowrap()
        .child(label);
    let button = control(story, action, label).h(CONTROL).px(px(16.)).rounded(PILL_RADIUS);
    if primary {
        button
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(SURFACE.into())
                    .hover(rgb(0xeae8e4).into())
                    .active(rgb(0xd8d6d2).into()),
            )
            .bg(rgb(WHITE))
            .text_color(SURFACE)
            .child(text)
    } else {
        button
            .ghost()
            .bg(rgba(0x262626b8))
            .text_color(rgb(WHITE))
            .child(text)
    }
}
