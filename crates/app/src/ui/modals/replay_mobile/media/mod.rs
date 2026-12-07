mod deck;
mod foil;
mod recap;
mod sleeve;

use std::{cell::RefCell, time::Instant};

use surco_core::Track;
use surco_engine::replay::{Ranked, Step, StoryData};

use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Selection {
    index: usize,
    opened: bool,
    flipped: bool,
    change: Option<(Instant, Change)>,
    drag: f32,
    dragging: bool,
}

#[derive(Clone, Copy)]
enum Change {
    Select { from: usize, direction: f32 },
    Open,
    Flip,
}

impl Selection {
    fn select(&mut self, index: usize, direction: f32) {
        if self.index != index {
            self.change = Some((
                Instant::now(),
                Change::Select {
                    from: self.index,
                    direction,
                },
            ));
            self.index = index;
            self.flipped = false;
        }
    }

    fn turn(&mut self, count: usize, forward: bool) {
        if count > 1 {
            let index = (self.index + if forward { 1 } else { count - 1 }) % count;
            self.select(index, if forward { 1. } else { -1. });
        }
    }

    fn open(&mut self) {
        self.opened = true;
        self.change = Some((Instant::now(), Change::Open));
    }

    fn flip(&mut self) {
        self.flipped = !self.flipped;
        self.change = Some((Instant::now(), Change::Flip));
    }
}

#[derive(Clone, Copy)]
pub(super) struct Scene {
    pub side: f32,
    pub tint: u32,
    pub motion: bool,
}

impl Scene {
    fn effect(self, selected: Selection) -> Option<(f32, Change)> {
        selected
            .change
            .filter(|_| self.motion)
            .map(|(since, change)| (since.elapsed().as_secs_f32(), change))
    }
}

type Viewer = Entity<RefCell<Selection>>;

pub(super) fn swipe(
    step: Step,
    forward: bool,
    summary: &Summary,
    viewer: &Viewer,
    cx: &mut Cx<'_>,
) -> bool {
    let mut selection = viewer.read(cx).borrow_mut();
    let count = match step {
        Step::Albums => summary.top_albums.len().min(5),
        Step::TopArtist if selection.opened => summary.top_artists.len().min(5),
        Step::Tops => 3,
        _ => return false,
    };
    selection.turn(count, forward);
    drop(selection);
    cx.notify();
    true
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    step: Step,
    data: &StoryData,
    scene: Scene,
    period: Period,
    viewer: &Viewer,
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let tint = scene.tint;
    let summary = &data.summary;
    let selected = *viewer.read(cx).borrow();
    if scene.effect(selected).is_some_and(|(elapsed, change)| {
        elapsed
            < match change {
                Change::Open => motion::PACK,
                Change::Flip => motion::FLIP,
                Change::Select { .. } => match step {
                    Step::Albums => motion::SLEEVE,
                    Step::TopArtist => {
                        if selected.index == summary.top_artists.len().min(5).saturating_sub(1) {
                            1.20
                        } else {
                            0.283
                        }
                    }
                    Step::Tops => motion::PAGE,
                    _ => motion::LENS,
                },
            }
    }) {
        window.request_animation_frame();
    }
    match step {
        Step::Songs => songs(summary, scene, selected, viewer, app, cx),
        Step::Albums => sleeve::albums(summary, scene, selected, viewer, app, cx),
        Step::TopArtist => deck::artists(summary, scene, period, selected, viewer, app, cx),
        Step::Artists => {
            let current = app.bridge.state.current().map(|track| track.id.clone());
            col()
                .gap_3()
                .child(section_heading(text("common-replay-top-artists")))
                .child(
                    col()
                        .gap_1()
                        .children(summary.top_artists.iter().take(5).enumerate().map(
                            |(index, rank)| {
                                let id = format!("story-artist:{index}");
                                let name = rank.track.artist.clone();
                                let active = current.as_ref() == Some(&rank.track.id);
                                let art = artist_art(app, &rank.track, 36., tint);
                                touch_control(
                                    Button::new(SharedString::from(id.clone()))
                                        .text()
                                        .w_full()
                                        .px_2()
                                        .rounded(px(CONTROL_RADIUS))
                                        .bg(if active {
                                            rgba(encore::BACKGROUND_TINTED_BASE)
                                        } else {
                                            rgba(0x00000000)
                                        })
                                        .accessibility_label(name.clone())
                                        .child(
                                            div()
                                                .w_full()
                                                .flex()
                                                .items_center()
                                                .gap_3()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .w(px(18.))
                                                        .text_sm()
                                                        .text_color(rgb(MUTED))
                                                        .child((index + 1).to_string()),
                                                )
                                                .child(art)
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .truncate()
                                                        .text_left()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(rgb(if active {
                                                            tint
                                                        } else {
                                                            PAPER
                                                        }))
                                                        .child(name),
                                                )
                                                .child(glyph(
                                                    if active && app.bridge.state.player.playing {
                                                        "pause"
                                                    } else {
                                                        "play"
                                                    },
                                                    14.,
                                                    PAPER,
                                                )),
                                        )
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            click(app, id.clone(), cx)
                                        })),
                                )
                            },
                        )),
                )
        }
        Step::Tops => recap::recap(summary, period, scene, selected, viewer, app, cx),
        _ => div(),
    }
}

fn col() -> Div {
    div().flex().flex_col()
}

pub(super) fn artwork(app: &mut SurcoApp, track: &Track, side: f32, tint: u32) -> Div {
    art(
        app,
        track.artwork_url.as_deref(),
        side,
        if side < 48. {
            CONTROL_RADIUS
        } else {
            PANEL_RADIUS
        },
        tint,
    )
}

fn artist_art(app: &mut SurcoApp, track: &Track, side: f32, tint: u32) -> Div {
    let portrait = app
        .bridge
        .state
        .replay_artist_artwork(track)
        .map(str::to_owned);
    art(
        app,
        portrait.as_deref().or(track.artwork_url.as_deref()),
        side,
        side * 0.5,
        tint,
    )
}

fn art(app: &mut SurcoApp, url: Option<&str>, side: f32, radius: f32, tint: u32) -> Div {
    let art = app.cover(url);
    div()
        .size(px(side))
        .flex_shrink_0()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(rgb(PANEL))
        .flex()
        .items_center()
        .justify_center()
        .child(match art {
            Some(art) => img(art)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(px(radius))
                .into_any_element(),
            None => glyph("music", (side * 0.28).clamp(14., 40.), tint).into_any_element(),
        })
}

pub(super) fn track_name(name: &str, artist: &str) -> Div {
    col()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_xl()
                .text_color(rgb(PAPER))
                .truncate()
                .child(name.to_owned()),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(MUTED))
                .truncate()
                .child(artist.to_owned()),
        )
}

fn control(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    primary: bool,
    viewer: &Viewer,
    cx: &mut Cx<'_>,
    select: impl Fn(&mut Selection) + 'static,
) -> Div {
    let view = viewer.clone();
    let button = Button::new(id.into())
        .small()
        .px_4()
        .font_weight(FontWeight::BOLD)
        .label(label.into());
    let button = if primary {
        button.primary().bg(rgb(ACCENT)).text_color(rgb(BG))
    } else {
        button.ghost().outline().text_color(rgb(PAPER))
    };
    touch_control(button.on_click(cx.listener(move |_, _, _, cx| {
        select(&mut view.read(cx).borrow_mut());
        cx.notify();
    })))
}

fn songs(
    summary: &Summary,
    scene: Scene,
    selected: Selection,
    viewer: &Viewer,
    app: &mut SurcoApp,
    cx: &mut Cx<'_>,
) -> Div {
    let Scene { side, tint, .. } = scene;
    let Some(rank) = summary.top_songs.get(selected.index) else {
        return div();
    };
    let (focus, zoom) = if let Some((elapsed, Change::Select { from, .. })) = scene.effect(selected)
    {
        let travel = motion::camera(motion::progress(elapsed, 0., 0.617));
        let through = motion::progress(elapsed, 0.984, 0.303).powi(2);
        (
            motion::mix(from as f32, selected.index as f32, travel),
            0.78 + 0.34 * travel - 0.12 * through,
        )
    } else {
        (selected.index as f32, 1.)
    };
    let tile = (side / 4.6).clamp(46., 58.);
    let tiles = div().w_full().flex().flex_wrap().gap_2().children(
        summary.top_songs.iter().enumerate().map(|(i, song)| {
            let viewer = viewer.clone();
            let chosen = i == selected.index;
            let lens = (1. - (focus - i as f32).abs() / 2.5).clamp(0.18, 1.);
            div()
                .id(("replay-grid-tile", i))
                .cursor_pointer()
                .size(px(tile + 4.))
                .rounded(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(if chosen { tint } else { PANEL }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |app, _, _, cx| {
                    let mut selection = viewer.read(cx).borrow_mut();
                    let direction = if i > selection.index { 1. } else { -1. };
                    selection.select(i, direction);
                    drop(selection);
                    click(app, format!("story-song:{i}"), cx);
                }))
                .child(artwork(app, &song.track, tile * (0.70 + 0.30 * lens), tint).opacity(lens))
        }),
    );
    let side = side * 0.85;
    col()
        .gap_3()
        .child(title(
            text(if selected.index == 0 {
                "mobile-replay-top-song"
            } else {
                "common-replay-top-songs"
            }),
            30.,
        ))
        .child(
            div()
                .rounded(px(12.))
                .size(px(side))
                .overflow_hidden()
                .bg(rgb(PANEL))
                .flex()
                .items_center()
                .justify_center()
                .child(artwork(app, &rank.track, side * zoom, tint)),
        )
        .child(track_name(&rank.track.title, &rank.track.artist))
        .child(
            div()
                .text_sm()
                .text_color(rgb(tint))
                .child(localized!("common-replay-plays-of", count = rank.plays)),
        )
        .child(tiles)
}

#[derive(Clone, Copy)]
enum Object {
    Sleeve,
    Deck,
}

fn object_input(
    viewer: Viewer,
    count: usize,
    object: Object,
    app: WeakEntity<SurcoApp>,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let delta = event.position - event.start_position;
                let mut selection = viewer.read(cx).borrow_mut();
                match event.phase {
                    TouchPhase::Started => {
                        if !bounds.contains(&event.start_position) {
                            return;
                        }
                        selection.dragging = true;
                        window.prevent_default();
                    }
                    TouchPhase::Moved if selection.dragging => {
                        selection.drag = f32::from(delta.x).clamp(-190., 190.);
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled if selection.dragging => {
                        selection.drag = 0.;
                        selection.dragging = false;
                        if event.phase == TouchPhase::Ended {
                            let horizontal =
                                delta.x.abs() > px(44.) && delta.x.abs() > delta.y.abs();
                            let tap = delta.x.abs() < px(12.) && delta.y.abs() < px(12.);
                            match object {
                                Object::Deck if !selection.opened && (tap || horizontal) => {
                                    selection.open()
                                }
                                Object::Deck if tap => selection.flip(),
                                _ if horizontal => selection.turn(count, delta.x < px(0.)),
                                _ => {}
                            }
                        }
                    }
                    _ => return,
                }
                drop(selection);
                let _ = app.update(cx, |_, cx| cx.notify());
                cx.stop_propagation();
            });
        },
    )
    .absolute()
    .inset_0()
}

fn rank_caption(rank: &Ranked) -> String {
    localized!(
        "common-replay-song-heard",
        plays = rank.plays,
        minutes = rank.minutes
    )
}
