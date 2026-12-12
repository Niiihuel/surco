use std::{
    collections::{HashMap, VecDeque},
    io,
    path::PathBuf,
    sync::{mpsc::Receiver, Arc},
    time::{Duration, Instant},
};

use futures::future::{select, Either};
use gpui_kit::{
    component::{
        input::{InputEvent, InputState},
        slider::SliderState,
    },
    AppContext, Context, Entity, Focusable, Image, ImageFormat, IntoElement, Keystroke, Render,
    Subscription, Task, Window,
};
use surco_engine::{
    backend::{self, Command, Event},
    i18n::{self, Language},
    player::PlayerView,
    scrobble::Accounts,
    state::{Collection, Profile, Session, Settings, State},
    storage::{restore_state, save_state, FileStorage},
    RasterImage, RasterImageFormat, UiAction, Wake,
};
use tokio::sync::{mpsc::UnboundedSender, watch};

mod card_hover;

use card_hover::CardHoverTransition;

const SAVE_DELAY: Duration = Duration::from_millis(750);
const PLAYBACK_TICK: Duration = Duration::from_millis(200);
const ANIMATION_TICK: Duration = Duration::from_millis(16);

/// The engine-facing part of the desktop host, independent of a window and worker thread.
pub struct HostBridge {
    pub state: State,
    storage: FileStorage,
    session: Option<Session>,
    saved: Saved,
    save_due: Option<Instant>,
}

// Compare the persisted values, not the transient UI state. Writing stays with engine storage.
struct Saved {
    volume: f32,
    collection: Collection,
    settings: Settings,
    sides: (bool, bool, f32, f32),
    equalizer: String,
    output: Option<String>,
    profile: Profile,
    session: Option<SessionMark>,
    scrobbling: Accounts,
}

/// What a saved session is compared by, without cloning its tracks on every tick.
#[derive(Clone, Copy, PartialEq)]
struct SessionMark {
    /// The ids of what plays and what is still to play, as far as the session keeps them.
    tracks: u64,
    position: f64,
    playing: bool,
}

/// A playing session's place is written this often; a pause or a new list writes it at once.
const POSITION_SAVE: f64 = 30.;

impl SessionMark {
    fn of(state: &State) -> Option<Self> {
        use std::hash::{Hash, Hasher};
        let current = state.current()?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::iter::once(current)
            .chain(
                state
                    .player
                    .upcoming
                    .iter()
                    .take(surco_engine::state::SESSION_KEPT),
            )
            .for_each(|track| track.id.hash(&mut hasher));
        Some(Self {
            tracks: hasher.finish(),
            position: state.player.position,
            playing: state.player.playing,
        })
    }

    /// Whether the session on disk is stale: another list, a pause, or far enough along.
    fn stale(saved: Option<Self>, now: Option<Self>) -> bool {
        match (saved, now) {
            (Some(saved), Some(now)) => {
                saved.tracks != now.tracks
                    || saved.playing != now.playing
                    || (!now.playing && saved.position != now.position)
                    || (saved.position - now.position).abs() >= POSITION_SAVE
            }
            (saved, now) => saved.is_some() != now.is_some(),
        }
    }
}

impl Saved {
    fn sides(state: &State) -> (bool, bool, f32, f32) {
        (
            state.library_open,
            state.panel_open,
            state.left_width,
            state.right_width,
        )
    }

    fn capture(state: &State) -> Self {
        Self {
            volume: state.volume,
            collection: state.collection.clone(),
            settings: state.settings,
            sides: Self::sides(state),
            equalizer: surco_engine::state::equalizer_text(state.equalizer),
            output: state.output.clone(),
            profile: state.profile.clone(),
            session: SessionMark::of(state),
            scrobbling: state.scrobbling.clone(),
        }
    }

    fn differs(&self, state: &State) -> bool {
        self.volume != state.volume
            || self.settings != state.settings
            || self.sides != Self::sides(state)
            || self.output != state.output
            || self.profile != state.profile
            || self.scrobbling != state.scrobbling
            || self.equalizer != surco_engine::state::equalizer_text(state.equalizer)
            || SessionMark::stale(self.session, SessionMark::of(state))
            || self.collection != state.collection
    }
}

impl HostBridge {
    pub fn restore(storage: FileStorage) -> Self {
        let (mut state, session) = restore_state(&storage);
        state.motion = !state.settings.reduce_motion;
        let saved = Saved::capture(&state);
        Self {
            state,
            storage,
            session,
            saved,
            save_due: None,
        }
    }

    pub fn startup_commands(&mut self) -> Vec<Command> {
        let state = &mut self.state;
        let settings = &state.settings;
        let mut commands = vec![
            Command::Volume(state.volume),
            Command::Equalizer(state.equalizer),
            Command::Autoplay(settings.autoplay),
            Command::Crossfade(f64::from(settings.crossfade)),
            Command::Quality(settings.quality.bps()),
            Command::Catalog(settings.catalog),
            Command::VideoHeight(settings.video_quality.height()),
            Command::Mono(settings.mono),
            Command::Normalize(settings.normalize),
            Command::SponsorBlock(settings.sponsorblock),
            Command::SkipSilence(settings.skip_silence),
        ];
        if let Some(output) = &state.output {
            commands.push(Command::Output(Some(output.clone())));
        }
        if state.scrobbling.any() {
            commands.push(Command::Scrobble(state.scrobbling.clone()));
        }
        if let Some(Session { tracks, position }) = self.session.take() {
            commands.push(Command::Session { tracks, position });
        }
        // After the session, so a list brought back plays shuffled as it was left.
        commands.push(Command::ShuffleOn(settings.shuffle));
        commands.extend(state.collection_covers());
        commands.extend(state.ask_picks());
        commands.extend(state.ask_news());
        // A first start goes through its steps: a name, then genres and artists that the home's
        // picks start from.
        if state.first_run() {
            commands.extend(state.begin_onboarding(false));
        }
        commands
    }

    pub fn dispatch(&mut self, action: &UiAction) -> Vec<Command> {
        let commands = self.state.update(action);
        self.state.motion = !self.state.settings.reduce_motion;
        self.mark_dirty(Instant::now());
        commands
    }

    fn mark_dirty(&mut self, now: Instant) {
        if self.save_due.is_none() && self.saved.differs(&self.state) {
            self.save_due = Some(now + SAVE_DELAY);
        }
    }

    pub fn flush(&mut self, now: Instant, force: bool) -> io::Result<()> {
        let Some(due) = self.save_due else {
            return Ok(());
        };
        if !force && now < due {
            return Ok(());
        }
        // Keep the retry off the fast path if the disk is unavailable.
        self.save_due = Some(now + SAVE_DELAY);
        if self.saved.differs(&self.state) {
            save_state(&mut self.storage, &self.state)?;
            self.saved = Saved::capture(&self.state);
        }
        self.save_due = None;
        Ok(())
    }
}

/// Bounded MRU cache of encoded GPUI images. GPUI decodes and paints them at display scale.
#[derive(Default)]
pub struct ArtworkCache(VecDeque<(String, Arc<Image>)>);

impl ArtworkCache {
    pub(crate) fn cover(&mut self, state: &State, url: Option<&str>) -> Option<Arc<Image>> {
        url.and_then(|url| state.artwork.get(url))
            .map(|image| self.get(image))
    }

    pub fn get(&mut self, raster: &RasterImage) -> Arc<Image> {
        let entry = if let Some(index) = self
            .0
            .iter()
            .position(|(digest, _)| digest == &raster.digest)
        {
            self.0.remove(index).expect("cache index exists")
        } else {
            let format = match raster.format {
                RasterImageFormat::Png => ImageFormat::Png,
                RasterImageFormat::Jpeg => ImageFormat::Jpeg,
                RasterImageFormat::Webp => ImageFormat::Webp,
                RasterImageFormat::Gif => ImageFormat::Gif,
            };
            (
                raster.digest.clone(),
                Arc::new(Image::from_bytes(format, raster.bytes().to_vec())),
            )
        };
        let image = entry.1.clone();
        self.0.push_front(entry);
        self.0.truncate(256);
        image
    }
}

/// Shows the engine's `value` in a field, unless a keyboard is still composing a word in it:
/// composed text reaches the engine only once committed, so until then it would be erased.
pub(crate) fn sync_input(
    input: &Entity<InputState>,
    value: &str,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    use gpui_kit::EntityInputHandler;
    if input.read(cx).value().as_ref() == value {
        return;
    }
    input.update(cx, |input, cx| {
        if input.marked_text_range(window, cx).is_none() {
            input.set_value(value.to_owned(), window, cx);
        }
    });
}

/// A phone's keyboard holds the word being typed as marked text, which emits no `Change` until
/// the word is committed (often only when something else is tapped): what is marked is sent
/// as typed too, so a search runs while typing rather than on the next tap.
fn follow_composition(
    input: &Entity<InputState>,
    id: &str,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Subscription {
    use gpui_kit::EntityInputHandler;
    let id = id.to_owned();
    let mut sent = String::new();
    cx.observe_in(input, window, move |app, input, window, cx| {
        let marked = input.update(cx, |input, cx| input.marked_text_range(window, cx).is_some());
        let value = input.read(cx).value().to_string();
        if !marked || value == sent {
            return;
        }
        sent.clone_from(&value);
        app.dispatch(
            UiAction::InputChanged {
                id: id.clone(),
                value,
            },
            cx,
        );
    })
}

pub(crate) struct SurcoApp {
    pub(crate) bridge: HostBridge,
    pub(crate) search: Entity<InputState>,
    pub(crate) seek: Entity<SliderState>,
    pub(crate) volume: Entity<SliderState>,
    pub(crate) video: crate::video_surface::VideoSurface,
    pub(crate) menu_anchor: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    pub(crate) track_menu_section: Option<crate::ui::modals::TrackMenuSection>,
    pub(crate) popup_menu: Option<crate::ui::menu::Menu>,
    pub(crate) lyrics_expanded: bool,
    pub(crate) lyrics_cover: bool,
    pub(crate) mobile_player_scroll: gpui_kit::ScrollHandle,
    /// The row a desktop table's drag-to-select last reached; None when no drag is on.
    pub(crate) marquee: Option<String>,
    pub(crate) wrapped_story: Option<Entity<crate::ui::modals::wrapped::WrappedStory>>,
    /// When the splash began, until the first screen's images are in and it fades out.
    pub(crate) splash: Option<Instant>,
    /// When the splash's wait ended, so its fade can run from there.
    pub(crate) splash_done: Option<Instant>,
    /// Held by the window itself when no field is, so keys still reach the app: Android's Back
    /// arrives as escape, and unheard it closes the app.
    pub(crate) root_focus: gpui_kit::FocusHandle,
    shelf_scrolls: HashMap<String, gpui_kit::ScrollHandle>,
    shelf_scroll_anims: HashMap<String, CardHoverTransition>,
    hover_transitions: HashMap<String, CardHoverTransition>,
    hover_animating: bool,
    inputs: HashMap<String, Entity<InputState>>,
    pub(crate) artwork: ArtworkCache,
    commands: UnboundedSender<Command>,
    events: Receiver<Event>,
    player: watch::Receiver<PlayerView>,
    wake: async_channel::Sender<()>,
    _subscriptions: Vec<Subscription>,
    _pump: Task<()>,
}

impl SurcoApp {
    pub(crate) fn new(
        mut bridge: HostBridge,
        offline_dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        i18n::set(
            bridge
                .state
                .settings
                .language
                .unwrap_or_else(Language::system),
        );
        // Capture our executable path at startup before any self-update replaces it on disk.
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if let Some(exe) = surco_engine::update::running() {
            #[cfg(windows)]
            let _ = std::fs::remove_file(exe.with_extension("old"));
            #[cfg(not(windows))]
            let _ = exe;
        }
        let (wake, wakes) = async_channel::bounded(1);
        let signal = wake.clone();
        let (commands, events, player) = backend::spawn(
            Arc::new(move || {
                let _ = signal.try_send(());
            }),
            offline_dir,
        );
        for command in bridge.startup_commands() {
            let _ = commands.send(command);
        }
        let pump = cx.spawn(async move |entity, cx| {
            let mut delay = None;
            loop {
                let recv = Box::pin(wakes.recv());
                if let Some(delay) = delay {
                    let timer = cx.background_executor().timer(delay);
                    if matches!(select(recv, timer).await, Either::Left((Err(_), _))) {
                        break;
                    }
                } else if recv.await.is_err() {
                    break;
                }
                let Ok(next) = entity.update(cx, |app, cx| app.pump(cx)) else {
                    break;
                };
                delay = next;
            }
        });
        let search = crate::ui::search_input(window, cx);
        let seek = crate::ui::slider(0.0, cx);
        let volume = crate::ui::slider(bridge.state.volume, cx);
        let search_focus = search.focus_handle(cx);
        let owner = cx.weak_entity();
        let window_id = window.window_handle().window_id();
        // The dispatch path may be empty after opening a track menu or clicking lyrics chrome.
        let shortcuts = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle().window_id() != window_id {
                return;
            }
            let key = &event.keystroke;
            let overlay_escape = key.key == "escape"
                && owner
                    .read_with(cx, |app, _| {
                        let state = &app.bridge.state;
                        state.menu.is_some()
                            || (state.mobile
                                && (state.creating.is_some()
                                    || state.queue_open
                                    || state.sleep_open
                                    || state.device_open
                                    || state.output_open))
                            || state.cinema
                            || (!state.mobile
                                && state.lyrics_open()
                                && (app.lyrics_expanded
                                    || app.lyrics_cover
                                    || window.is_fullscreen()))
                    })
                    .unwrap_or(false);
            if !crate::ui::is_search_shortcut(key) && !overlay_escape {
                return;
            }
            if matches!(
                owner.update(cx, |app, cx| app.handle_key_down(key, window, cx)),
                Ok(true)
            ) {
                cx.stop_propagation();
            }
        });
        let subscriptions = vec![
            shortcuts,
            crate::ui::subscribe_search(&search, window, cx),
            follow_composition(&search, "search", window, cx),
            cx.on_focus_in(&search_focus, window, |_, _, cx| cx.notify()),
            cx.on_focus_out(&search_focus, window, |_, _, _, cx| cx.notify()),
            crate::ui::subscribe_slider(&seek, "seek", cx),
            crate::ui::subscribe_slider(&volume, "volume", cx),
        ];
        Self {
            bridge,
            search,
            seek,
            volume,
            video: crate::video_surface::VideoSurface::default(),
            menu_anchor: None,
            track_menu_section: None,
            popup_menu: None,
            lyrics_expanded: false,
            lyrics_cover: false,
            mobile_player_scroll: gpui_kit::ScrollHandle::new(),
            marquee: None,
            wrapped_story: None,
            splash: Some(Instant::now()),
            splash_done: None,
            root_focus: cx.focus_handle(),
            shelf_scrolls: HashMap::new(),
            shelf_scroll_anims: HashMap::new(),
            hover_transitions: HashMap::new(),
            hover_animating: false,
            inputs: HashMap::new(),
            artwork: ArtworkCache::default(),
            commands,
            events,
            player,
            wake,
            _subscriptions: subscriptions,
            _pump: pump,
        }
    }

    pub(crate) fn wake_handle(&self) -> Wake {
        let signal = self.wake.clone();
        Arc::new(move || {
            let _ = signal.try_send(());
        })
    }

    pub(crate) fn text_input(
        &mut self,
        id: &str,
        value: &str,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let entity = if let Some(existing) = self.inputs.get(id) {
            existing.clone()
        } else {
            let placeholder = placeholder.to_owned();
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            let action_id = id.to_owned();
            let dismiss_on_submit = crate::ui::mobile_layout()
                && matches!(
                    id,
                    "onboarding-name" | "onboarding-search" | "handoff-address"
                );
            if dismiss_on_submit {
                let focus = input.focus_handle(cx);
                self._subscriptions
                    .push(cx.on_focus_in(&focus, window, |_, _, cx| cx.notify()));
                self._subscriptions
                    .push(cx.on_focus_out(&focus, window, |_, _, _, cx| cx.notify()));
            }
            let sub = cx.subscribe_in(
                &input,
                window,
                move |app, input, event: &InputEvent, window, cx| {
                    let value = input.read(cx).value().to_string();
                    let action = match event {
                        InputEvent::Change => UiAction::InputChanged {
                            id: action_id.clone(),
                            value,
                        },
                        InputEvent::PressEnter { .. } => {
                            if dismiss_on_submit {
                                app.dismiss_keyboard(window, cx);
                            }
                            UiAction::Submitted {
                                id: action_id.clone(),
                                value,
                            }
                        }
                        _ => return,
                    };
                    app.dispatch(action, cx);
                },
            );
            self._subscriptions.push(sub);
            self._subscriptions
                .push(follow_composition(&input, id, window, cx));
            self.inputs.insert(id.to_owned(), input.clone());
            input
        };
        sync_input(&entity, value, window, cx);
        entity
    }

    pub(crate) fn dismiss_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.root_focus.focus(window, cx);
        window.dismiss_virtual_keyboard();
    }

    /// The current text of a `text_input` field, or empty when it was never created.
    pub(crate) fn input_value(&self, id: &str, cx: &Context<Self>) -> String {
        self.inputs
            .get(id)
            .map_or_else(String::new, |input| input.read(cx).value().to_string())
    }

    pub(crate) fn image_for(&mut self, raster: &RasterImage) -> Arc<Image> {
        self.artwork.get(raster)
    }

    pub(crate) fn shelf_scroll(&mut self, id: &str) -> gpui_kit::ScrollHandle {
        self.shelf_scrolls.entry(id.to_owned()).or_default().clone()
    }

    /// Smoothly glides a horizontal shelf carousel to `target_x` using Encore's
    /// `cubic-bezier(.3,0,0,1)` curve over 300ms (or snaps immediately when reduced motion is on).
    pub(crate) fn animate_shelf_scroll(&mut self, id: &str, target_x: f32, cx: &mut Context<Self>) {
        let handle = self.shelf_scroll(id);
        let max_x = f32::from(handle.max_offset().x).max(0.0);
        let clamped = target_x.clamp(-max_x, 0.0);
        let mut offset = handle.offset();
        let current = f32::from(offset.x);
        if self.bridge.state.settings.reduce_motion || (clamped - current).abs() < 0.5 {
            self.shelf_scroll_anims.remove(id);
            offset.x = gpui_kit::px(clamped);
            handle.set_offset(offset);
            cx.notify();
            return;
        }
        let now = Instant::now();
        let entry = self
            .shelf_scroll_anims
            .entry(id.to_owned())
            .or_insert_with(|| CardHoverTransition::new(current, now));
        entry.retarget_with_motion(clamped, now, crate::theme::encore::MOTION_SLOW, false);
        let _ = self.wake.try_send(());
        cx.notify();
    }

    fn step_shelf_scrolls(&mut self, now: Instant, instant: bool) {
        self.shelf_scroll_anims.retain(|id, tr| {
            let Some(handle) = self.shelf_scrolls.get(id) else {
                return false;
            };
            let mut offset = handle.offset();
            offset.x = gpui_kit::px(if instant { tr.target() } else { tr.value(now) });
            handle.set_offset(offset);
            !instant && tr.is_active(now)
        });
    }

    /// Drives smooth 200ms Spotify hover glide transitions (`.Fsmfu0OPeDuZT7x2AmOA`) when
    /// moving the pointer between cards so entering/leaving cards animate simultaneously.
    pub(crate) fn set_card_hover(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        let now = Instant::now();
        let instant = self.bridge.state.settings.reduce_motion;
        let target = if hovered { 1.0 } else { 0.0 };
        let entry = self
            .hover_transitions
            .entry(id.to_owned())
            .or_insert_with(|| CardHoverTransition::new(0.0, now));
        if (entry.target() - target).abs() > 0.01 {
            entry.retarget_with_motion(target, now, crate::theme::encore::MOTION_BASE, instant);
            let _ = self.wake.try_send(());
            cx.notify();
        }
    }

    pub(crate) fn card_hover_progress(&self, id: &str, now: Instant) -> f32 {
        self.hover_transitions
            .get(id)
            .map_or(0.0, |tr| tr.value(now))
    }

    pub(crate) fn point_at(&mut self, entry: Option<&str>, cx: &mut Context<Self>) {
        if self.bridge.state.point_at(entry) {
            let _ = self.wake.try_send(());
            cx.notify();
        }
    }

    pub(crate) fn open_menu_at(
        &mut self,
        id: String,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.menu_anchor = Some(position);
        self.dispatch(UiAction::Clicked { id }, cx);
    }

    pub(crate) fn dispatch(&mut self, action: UiAction, cx: &mut Context<Self>) {
        // The phone's sheet for a popup menu closes it once it has slid away.
        if matches!(&action, UiAction::Clicked { id } if id == "popup-menu-close") {
            self.popup_menu = None;
            cx.notify();
            return;
        }
        // The Wrapped drawer's sheet dismisses itself once it has slid away.
        if matches!(&action, UiAction::Clicked { id } if id == "wrapped-drawer-close") {
            if let Some(story) = self.wrapped_story.clone() {
                story.update(cx, |story, cx| {
                    story.close_drawer();
                    cx.notify();
                });
            }
            cx.notify();
            return;
        }
        if let UiAction::Clicked { id } = &action {
            if id == "mobile-playing"
                && self.bridge.state.page != surco_engine::state::Page::Playing
            {
                self.mobile_player_scroll
                    .set_offset(gpui_kit::Point::default());
            }
            if self.bridge.state.lyrics_open() {
                match id.as_str() {
                    "lyrics-mode" | "lyrics-cover" | "lyrics-expand" => {
                        match id.as_str() {
                            "lyrics-expand" => self.lyrics_expanded = !self.lyrics_expanded,
                            _ => self.lyrics_cover = id == "lyrics-cover",
                        }
                        cx.notify();
                        return;
                    }
                    "queue"
                    | "activity"
                    | "toggle-panel"
                    | "toggle-panel-open"
                    | "toggle-library"
                    | "toggle-library-open" => self.lyrics_expanded = false,
                    "lyrics" if self.lyrics_cover => {
                        self.lyrics_cover = false;
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            }
        }
        let reduced_before = self.bridge.state.settings.reduce_motion;
        let commands = self.bridge.dispatch(&action);
        if self.bridge.state.menu.is_none() {
            self.menu_anchor = None;
            self.track_menu_section = None;
        }
        if !self.bridge.state.lyrics_open() {
            self.lyrics_expanded = false;
            self.lyrics_cover = false;
        }
        if !reduced_before && self.bridge.state.settings.reduce_motion {
            let now = Instant::now();
            for transition in self.hover_transitions.values_mut() {
                transition.retarget_with_motion(transition.target(), now, Duration::ZERO, true);
            }
            self.step_shelf_scrolls(now, true);
        }
        self.send(commands);
        self.handle_side_effects(cx);
        let _ = self.wake.try_send(());
        cx.notify();
    }

    pub(crate) fn handle_key_down(
        &mut self,
        ks: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.wrapped_story.is_some() {
            return crate::ui::is_search_shortcut(ks);
        }
        let mods = &ks.modifiers;

        // Ctrl+K / Ctrl+L focuses the global search bar from anywhere.
        if crate::ui::is_search_shortcut(ks) {
            self.search.focus_handle(cx).focus(window, cx);
            return true;
        }

        // Escape dismisses topmost overlay, menu, or cinema mode.
        if ks.key == "escape" {
            let s = &self.bridge.state;
            let dismiss = if s.confirm.is_some() {
                Some("confirm-cancel")
            } else if s.create_menu_open {
                Some("create-menu-close")
            } else if s.confirm_delete.is_some() {
                Some("pl-delete-cancel")
            } else if s.playlist_edit.is_some() {
                Some("pl-edit-cancel")
            } else if s.menu.is_some() {
                if self.track_menu_section.take().is_some() {
                    self.root_focus.focus(window, cx);
                    cx.notify();
                    return true;
                }
                Some("menu-close")
            } else if s.creating.is_some() && crate::ui::mobile_layout() {
                self.root_focus.focus(window, cx);
                Some("playlist-cancel")
            } else if s.account_open {
                Some("account-dismiss")
            } else if s.device_open {
                Some("device-dismiss")
            } else if s.output_open {
                Some("setting:output-dismiss")
            } else if s.sleep_open {
                Some("sleep-dismiss")
            } else if s.mobile && s.queue_open {
                Some("queue-dismiss")
            } else if s.cropping.is_some() {
                Some("crop-cancel")
            } else if s.sharing.is_some() {
                Some("share-close")
            } else if s.onboarding.is_some() {
                // Android's back arrives as escape: a step back, or out when opened from Settings.
                Some("onboarding-cancel")
            } else if s.handoff.is_some() {
                Some("handoff-close")
            } else if s.importing.is_some() {
                Some("import-cancel")
            } else if s.profile_draft.is_some() {
                Some("profile-cancel")
            } else if s.selecting.is_some() && !s.mobile {
                Some("select-cancel")
            } else if s.cinema {
                Some("cinema")
            } else {
                None
            };
            if let Some(id) = dismiss {
                self.dispatch(UiAction::Clicked { id: id.into() }, cx);
                return true;
            } else if !s.mobile && s.lyrics_open() && window.is_fullscreen() {
                window.toggle_fullscreen();
                return true;
            } else if s.lyrics_open() && self.lyrics_expanded {
                self.lyrics_expanded = false;
                cx.notify();
                return true;
            } else if self.lyrics_cover && s.lyrics_open() {
                self.lyrics_cover = false;
                cx.notify();
                return true;
            } else if s.query.is_empty() && self.search.focus_handle(cx).is_focused(window) {
                window.blur(cx);
                cx.notify();
                return true;
            }
            return false;
        }

        // Alt+Left / Alt+Right browser-style history navigation.
        if mods.alt && ks.key == "left" && self.bridge.state.can_go_back() {
            self.dispatch(UiAction::Clicked { id: "back".into() }, cx);
            return true;
        }
        if mods.alt && ks.key == "right" && self.bridge.state.can_go_forward() {
            self.dispatch(
                UiAction::Clicked {
                    id: "forward".into(),
                },
                cx,
            );
            return true;
        }

        // Ctrl+Left/Right skips tracks; Ctrl+Up/Down adjusts volume.
        if mods.control || mods.platform {
            match ks.key.as_str() {
                "left" => {
                    self.dispatch(
                        UiAction::Clicked {
                            id: "previous".into(),
                        },
                        cx,
                    );
                    return true;
                }
                "right" => {
                    self.dispatch(UiAction::Clicked { id: "next".into() }, cx);
                    return true;
                }
                "up" => {
                    let next = (self.bridge.state.volume + 0.05).clamp(0.0, 1.0);
                    self.dispatch(
                        UiAction::SliderChanged {
                            id: "volume".into(),
                            fraction: next,
                            committed: true,
                        },
                        cx,
                    );
                    return true;
                }
                "down" => {
                    let next = (self.bridge.state.volume - 0.05).clamp(0.0, 1.0);
                    self.dispatch(
                        UiAction::SliderChanged {
                            id: "volume".into(),
                            fraction: next,
                            committed: true,
                        },
                        cx,
                    );
                    return true;
                }
                _ => {}
            }
        }

        // Plain Space toggles play/pause only when no text input is focused.
        let any_input_focused = self.search.focus_handle(cx).is_focused(window)
            || self
                .inputs
                .values()
                .any(|i| i.focus_handle(cx).is_focused(window));
        if !any_input_focused && ks.key == "space" && !mods.control && !mods.alt && !mods.platform {
            self.dispatch(
                UiAction::Clicked {
                    id: "play-pause".into(),
                },
                cx,
            );
            return true;
        }
        // A track table's picks: Ctrl or Cmd+A picks every row, and Delete takes the picked rows
        // out of the own list. Only while no field or menu has the keyboard, and on the desktop.
        let table_keys = !any_input_focused
            && !self.bridge.state.mobile
            && self.popup_menu.is_none()
            && self.bridge.state.menu.is_none();
        if table_keys
            && (mods.control || mods.platform)
            && !mods.alt
            && !mods.shift
            && ks.key == "a"
            && !self.bridge.state.page_rows().is_empty()
        {
            self.dispatch(
                UiAction::Clicked {
                    id: "select-all".into(),
                },
                cx,
            );
            return true;
        }
        if table_keys
            && matches!(ks.key.as_str(), "delete" | "backspace")
            && !mods.control
            && !mods.alt
            && !mods.platform
            && self.bridge.state.selection_count() > 0
            && self.bridge.state.can_reorder_selection()
        {
            self.dispatch(
                UiAction::Clicked {
                    id: "select-remove".into(),
                },
                cx,
            );
            return true;
        }
        // Enter plays the selected row of a track table, unless a menu or a field has the keyboard.
        if !any_input_focused
            && ks.key == "enter"
            && !mods.control
            && !mods.alt
            && !mods.platform
            && self.popup_menu.is_none()
            && self.bridge.state.menu.is_none()
        {
            if let Some(row) = self.bridge.state.selected_row.clone() {
                self.dispatch(UiAction::Clicked { id: row }, cx);
                return true;
            }
        }
        false
    }

    pub(crate) fn send(&self, commands: Vec<Command>) {
        for command in commands {
            let _ = self.commands.send(command);
        }
    }

    fn handle_side_effects(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.bridge.state.copy.take() {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        }
        // Without a system share sheet the text goes to the clipboard instead.
        if let Some(text) = self
            .bridge
            .state
            .share_out
            .take()
            .filter(|text| !crate::share(text))
        {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
            self.bridge.state.copied = true;
        }
        if let Some(url) = self.bridge.state.open_url.take() {
            cx.open_url(&url);
        }
        if let Some(target_id) = self.bridge.state.paste.take() {
            if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                let cmds = self.bridge.dispatch(&UiAction::InputChanged {
                    id: target_id,
                    value: pasted,
                });
                self.send(cmds);
            }
        }
        if std::mem::take(&mut self.bridge.state.restart) {
            self.flush(true);
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if let Some(exe) = surco_engine::update::running()
                .map(PathBuf::from)
                .or_else(|| std::env::current_exe().ok())
            {
                if let Err(error) = std::process::Command::new(&exe).spawn() {
                    eprintln!("Could not restart Surco ({}): {error}", exe.display());
                }
            }
            cx.quit();
        }
    }

    fn pump(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let now = Instant::now();
        let mut changed = false;

        // Drain all queued backend events in a single batch so rapid cover/search responses coalesce.
        let mut drained = 0usize;
        while let Ok(event) = self.events.try_recv() {
            let commands = self.bridge.state.apply(event);
            self.send(commands);
            changed = true;
            drained += 1;
            if drained >= 128 {
                break;
            }
        }
        if drained >= 128 {
            let _ = self.wake.try_send(());
        }

        if self.player.has_changed().unwrap_or(false) {
            let player = self.player.borrow_and_update().clone();
            let commands = self.bridge.state.show(player);
            self.send(commands);
            changed = true;
        }
        if self
            .bridge
            .state
            .search_due
            .as_ref()
            .is_some_and(|(_, due)| *due <= now)
        {
            let commands = self.bridge.state.search_tick(now);
            self.send(commands);
            changed = true;
        }
        if self
            .bridge
            .state
            .playlist_find_due
            .as_ref()
            .is_some_and(|(_, due)| *due <= now)
        {
            let commands = self.bridge.state.find_tick(now);
            self.send(commands);
            changed = true;
        }
        if self
            .bridge
            .state
            .onboarding_search_due()
            .is_some_and(|due| due <= now)
        {
            let commands = self.bridge.state.onboarding_tick(now);
            self.send(commands);
            changed = true;
        }
        self.handle_side_effects(cx);

        if changed {
            self.bridge.mark_dirty(now);
        }
        let wake = self.wake_handle();
        let video_changed = self.video.sync(&self.bridge.state, &wake);
        // Draw the final offset too, even if no animation needs another tick.
        let stepped_scrolls = !self.shelf_scroll_anims.is_empty();
        self.step_shelf_scrolls(now, false);
        let scroll_animating = !self.shelf_scroll_anims.is_empty();
        // Prune settled 0.0 hover transitions so the map stays tiny.
        self.hover_transitions
            .retain(|_, tr| tr.is_active(now) || tr.value(now) > 0.001);
        let hover_animating = self.hover_transitions.values().any(|tr| tr.is_active(now));
        let hover_settled =
            std::mem::replace(&mut self.hover_animating, hover_animating) && !hover_animating;
        let animating = self.bridge.state.is_sliding(now)
            || self.bridge.state.ambient()
            || hover_animating
            || scroll_animating;
        self.flush(false);
        if changed
            || video_changed
            || animating
            || hover_settled
            || stepped_scrolls
            || self.bridge.state.player.playing
        {
            cx.notify();
        }

        let state = &self.bridge.state;
        [
            self.bridge.save_due,
            state.search_due.as_ref().map(|(_, due)| *due),
            state.playlist_find_due.as_ref().map(|(_, due)| *due),
            state.onboarding_search_due(),
            animating.then_some(now + ANIMATION_TICK),
            state.player.playing.then_some(now + PLAYBACK_TICK),
        ]
        .into_iter()
        .flatten()
        .min()
        .map(|due| due.saturating_duration_since(Instant::now()))
    }

    pub(crate) fn cover(&mut self, url: Option<&str>) -> Option<Arc<Image>> {
        self.artwork.cover(&self.bridge.state, url)
    }

    fn flush(&mut self, force: bool) {
        if let Err(error) = self.bridge.flush(Instant::now(), force) {
            eprintln!("Could not save Surco state: {error}");
        }
    }
}

impl Drop for SurcoApp {
    fn drop(&mut self) {
        self.flush(true);
    }
}

impl Render for SurcoApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.video.prepare_draw(window);
        crate::ui::render(self, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::encore::MOTION_BASE;

    #[test]
    fn card_hover_uses_css_time_easing_and_reverses_without_jumping() {
        let start = Instant::now();
        let mut hover = CardHoverTransition::new(0.0, start);
        hover.retarget_with_motion(1.0, start, MOTION_BASE, false);
        assert_eq!(hover.value(start), 0.0);
        for (ms, expected) in [(50, 0.534077), (100, 0.870363), (150, 0.974958)] {
            let now = start + Duration::from_millis(ms);
            assert!(hover.is_active(now));
            let actual = hover.value(now);
            assert!(
                (actual - expected).abs() < 1e-5,
                "at {ms}ms: {actual} != {expected}"
            );
        }
        assert_eq!(hover.value(start + MOTION_BASE), 1.0);
        assert!(!hover.is_active(start + MOTION_BASE));

        let reverse = start + MOTION_BASE / 2;
        let before = hover.value(reverse);
        hover.retarget_with_motion(0.0, reverse, MOTION_BASE, false);
        assert_eq!(hover.value(reverse), before);
        assert!(hover.value(reverse + MOTION_BASE / 2) < before);
        assert_eq!(hover.value(reverse + MOTION_BASE), 0.0);
        assert!(!hover.is_active(reverse + MOTION_BASE));
    }

    #[test]
    fn card_hover_reduced_motion_snaps_both_ways() {
        let now = Instant::now();
        let mut hover = CardHoverTransition::new(0.0, now);
        for target in [1.0, 0.0] {
            hover.retarget_with_motion(target, now, MOTION_BASE, true);
            assert_eq!(hover.value(now), target);
            assert!(!hover.is_active(now));
        }
    }

    #[test]
    fn a_playing_session_is_written_on_a_new_list_a_pause_or_every_half_minute() {
        let mark = |tracks, position, playing| {
            Some(SessionMark {
                tracks,
                position,
                playing,
            })
        };
        let saved = mark(1, 10., true);
        assert!(
            !SessionMark::stale(saved, mark(1, 10.2, true)),
            "a tick is not a save"
        );
        assert!(!SessionMark::stale(saved, mark(1, 39., true)));
        assert!(
            SessionMark::stale(saved, mark(1, 40., true)),
            "half a minute along is"
        );
        assert!(
            SessionMark::stale(saved, mark(2, 10.2, true)),
            "another list is"
        );
        assert!(
            SessionMark::stale(saved, mark(1, 10.2, false)),
            "a pause is"
        );
        assert!(
            SessionMark::stale(mark(1, 10., false), mark(1, 3., false)),
            "a seek while paused is"
        );
        assert!(SessionMark::stale(saved, None) && SessionMark::stale(None, saved));
        assert!(!SessionMark::stale(None, None));
    }
}
