//! The TOP 20 drawer: a draggable, scrollable bottom sheet over the ranking slides.

use std::{
    f32::consts::PI,
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::{Datelike, Local, TimeZone};
use gpui_kit::{prelude::*, *};
use surco_engine::wrapped::WrappedReport;

use crate::{
    host::SurcoApp,
    icons::bundled_glyph,
    ui::modals::{
        sheet::{self, HANDLE_HEIGHT},
        SheetSize,
    },
};

use super::{
    components::chrome::equalizer,
    fx::demo_art::{self, CoverArt},
    motion,
    slides::grouped,
    story::{art, DrawerKind, WrappedStory, PORTRAIT},
    tokens::{hairline, TypeRole, FRAME_RADIUS, WHITE},
};

const ID: &str = "wrapped-drawer";
const CLOSE: &str = "wrapped-drawer-close";
/// The sheet shows its loading copy this long before expanding into the full TOP 20 list.
const LOADING: Duration = Duration::from_millis(850);
const GROW: Duration = Duration::from_millis(300);
const LIST_LEN: usize = 20;
const COVER: f32 = 40.;
/// The list fades in once the sheet has grown to full height.
const LIST_IN: Duration = Duration::from_millis(320);
/// The slide's field glows behind the sheet's top this tall, then fades into the sheet grey.
const GLOW: f32 = 152.;
/// Extra draggable zone covering the pinned title + period banner below the sheet handle.
const HEADER_DRAG_ZONE: f32 = 96.;
const PILL: f32 = 24.;
const IDLE_DOT: f32 = 24.;
const MAX_BAR: f32 = 76.;
const CORAL: u32 = 0xf08a80;
const LAVENDER: u32 = 0x8e95f7;
const LIME: u32 = 0xc5f06d;
const TEAL: u32 = 0x7fe0c6;
/// The sheet's own charcoal grey, which the field's glow sinks into.
const SHEET: u32 = 0x232323;
/// The sheet's top corners: GPUI does not clip children to them, so the glow carries them too.
const SHEET_RADIUS: f32 = 20.;
const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

/// One ranked row, copied out of the report so the story is free while the sheet renders.
struct Entry {
    name: String,
    detail: Option<String>,
    plays: u64,
    monthly: [u32; 12],
    image: Option<String>,
    /// The song a tap plays/toggles: the track itself, or the artist's/album's most heard one.
    song: Option<String>,
}

fn ranked_rows(report: &WrappedReport, kind: DrawerKind) -> Vec<Entry> {
    match kind {
        DrawerKind::Songs => report
            .top_tracks
            .iter()
            .take(LIST_LEN)
            .map(|ranked| Entry {
                name: ranked.item.title.clone(),
                detail: Some(ranked.item.artist.clone()),
                plays: ranked.plays,
                monthly: ranked.monthly,
                image: ranked.item.artwork_url.clone(),
                song: Some(ranked.item.id.clone()),
            })
            .collect(),
        DrawerKind::Albums => report
            .top_albums
            .iter()
            .take(LIST_LEN)
            .map(|ranked| Entry {
                name: ranked.item.title.clone(),
                detail: ranked.item.artist.clone(),
                plays: ranked.plays,
                monthly: ranked.monthly,
                image: ranked
                    .item
                    .artwork_url
                    .clone()
                    .or_else(|| ranked.preview.as_ref().and_then(|t| t.artwork_url.clone())),
                song: ranked.preview.as_ref().map(|track| track.id.clone()),
            })
            .collect(),
        DrawerKind::Artists => report
            .top_artists
            .iter()
            .take(LIST_LEN)
            .map(|ranked| Entry {
                name: ranked.item.name.clone(),
                detail: None,
                plays: ranked.plays,
                monthly: ranked.monthly,
                image: ranked
                    .item
                    .artwork_url
                    .clone()
                    .or_else(|| ranked.preview.as_ref().and_then(|t| t.artwork_url.clone())),
                song: ranked.preview.as_ref().map(|track| track.id.clone()),
            })
            .collect(),
    }
}

pub(crate) fn render(
    app: &mut SurcoApp,
    story: &Entity<WrappedStory>,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    let (kind, opened, expanded, scroll, period, entries, motion, muted, glow) = {
        let state = story.read(cx);
        let drawer = state.drawer()?;
        (
            drawer.kind,
            drawer.opened,
            drawer.expanded,
            drawer.scroll.clone(),
            period_label(state.report()),
            ranked_rows(state.report(), drawer.kind),
            state.motion() && !cx.reduce_motion(),
            state.muted(),
            state.field_image(),
        )
    };
    let now = Instant::now();
    let waited = now.duration_since(opened);
    let loading = waited < LOADING;
    let current_song = app.bridge.state.current().map(|track| track.id.clone());
    let is_playing = app.bridge.state.player.playing;
    if !loading && motion && is_playing && window.is_visible() && window.is_window_active() {
        window.request_animation_frame();
    }
    let content = if loading {
        // Keeps frames coming so the sheet switches to the list on time.
        window.request_animation_frame();
        loading_copy(waited).into_any_element()
    } else {
        let shown = now.duration_since(opened + LOADING);
        if motion && shown < LIST_IN {
            window.request_animation_frame();
        }
        let fade = if motion {
            motion::ease_out(shown.as_secs_f32() / LIST_IN.as_secs_f32())
        } else {
            1.
        };
        let covers: Vec<_> = entries
            .iter()
            .map(|entry| app.cover(entry.image.as_deref()))
            .collect();
        let open = expanded.map(|(row, at)| (row, grown(at, now, motion, window)));
        let scale = window.scale_factor();
        let eq = equalizer(waited, motion && is_playing);
        full(
            FullProps {
                kind,
                period,
                entries,
                covers,
                open,
                scroll,
                scale,
                glow,
                fade,
                current_song,
                is_playing,
                muted,
                eq,
            },
            cx,
        )
        .into_any_element()
    };
    let size = if loading {
        SheetSize::Content
    } else {
        SheetSize::Full
    };
    let drag_zone = if loading { 0. } else { HEADER_DRAG_ZONE };
    let sheet = sheet::render_with_drag_zone(
        ID,
        content,
        Some(CLOSE),
        size,
        drag_zone,
        motion,
        window,
        cx,
    );
    if crate::ui::mobile_layout() {
        return Some(sheet);
    }
    // On desktop the sheet rises inside the story's portrait frame, as on the phone.
    let area = window.viewport_size();
    let frame_height = (area.height - px(32.)).max(px(1.));
    let width = (frame_height * PORTRAIT).max(px(300.)).min(area.width);
    Some(
        div()
            .absolute()
            .top(px(16.))
            .bottom(px(16.))
            .left((area.width - width) / 2.)
            .w(width)
            .overflow_hidden()
            .rounded(FRAME_RADIUS)
            .child(sheet),
    )
}

/// How far a row's months have grown since it was unfolded, requesting frames until they are full.
fn grown(at: Instant, now: Instant, motion: bool, window: &mut Window) -> f32 {
    if !motion {
        return 1.;
    }
    let elapsed = now.duration_since(at);
    if elapsed < GROW {
        window.request_animation_frame();
    }
    motion::ease_out(elapsed.as_secs_f32() / GROW.as_secs_f32())
}

fn ink(kind: DrawerKind) -> u32 {
    match kind {
        DrawerKind::Songs => CORAL,
        DrawerKind::Albums => LIME,
        DrawerKind::Artists => LAVENDER,
    }
}

fn loading_copy(elapsed: Duration) -> Div {
    // One turn a second; each tick fades behind the lit one.
    let lit = elapsed.as_secs_f32() * 8.;
    let ticks = (0..8).map(|tick| {
        let angle = tick as f32 * PI / 4.;
        let behind = (lit - tick as f32).rem_euclid(8.);
        div()
            .absolute()
            .left(px(8. + 7. * angle.sin() - 1.5))
            .top(px(8. - 7. * angle.cos() - 1.5))
            .size(px(3.))
            .rounded_full()
            .bg(rgb(WHITE))
            .opacity(1. - behind / 8. * 0.8)
    });
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .text_center()
        .gap_3()
        .px(px(40.))
        .py(px(64.))
        .child(
            TypeRole::Display
                .apply(div(), px(260.))
                .text_size(px(22.))
                .line_height(px(26.))
                .text_color(rgb(WHITE))
                .child("Cargando los comprobantes musicales"),
        )
        .child(
            TypeRole::Body
                .apply(div(), px(260.))
                .text_size(px(13.))
                .text_color(rgba(0xfaf9f6b8))
                .child("Haciendo los cálculos por vos…"),
        )
        .child(div().mt_4().relative().size(px(16.)).children(ticks))
}

struct FullProps {
    kind: DrawerKind,
    period: String,
    entries: Vec<Entry>,
    covers: Vec<Option<Arc<Image>>>,
    open: Option<(usize, f32)>,
    scroll: ScrollHandle,
    scale: f32,
    glow: Option<Arc<RenderImage>>,
    fade: f32,
    current_song: Option<String>,
    is_playing: bool,
    muted: bool,
    eq: [f32; 3],
}

fn full(props: FullProps, cx: &mut Context<SurcoApp>) -> Div {
    let FullProps {
        kind,
        period,
        entries,
        covers,
        open,
        scroll,
        scale,
        glow,
        fade,
        current_song,
        is_playing,
        muted,
        eq,
    } = props;
    let color = ink(kind);
    let (title, description, column) = match kind {
        DrawerKind::Songs => (
            "Top canciones",
            "El ranking de tus top canciones depende de la cantidad de veces que reprodujiste cada una.",
            "Canción",
        ),
        DrawerKind::Albums => (
            "Top álbumes",
            "El ranking de tus top álbumes depende de la cantidad de veces que escuchaste sus canciones.",
            "Álbum",
        ),
        DrawerKind::Artists => (
            "Top artistas",
            "Tus top artistas se calculan en función de tus reproducciones. Cuando una canción pertenece a un artista, la reproducción cuenta por completo.",
            "Artista",
        ),
    };
    let counted = match kind {
        DrawerKind::Songs | DrawerKind::Albums => "Reproducciones",
        DrawerKind::Artists => "Reproducciones compensadas",
    };
    // The slide's thermal field shows through the sheet's top edge and sinks into its grey.
    // It rises under the sheet's handle so the glow runs from the very edge.
    let band = div()
        .absolute()
        .top(px(-HANDLE_HEIGHT))
        .left_0()
        .right_0()
        .h(px(GLOW * 1.4 + HANDLE_HEIGHT))
        .overflow_hidden()
        .when(glow.is_none(), |band| {
            band.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_t(px(SHEET_RADIUS))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(rgba(color << 8 | 0x8c), 0.),
                        linear_color_stop(rgba(TEAL << 8 | 0x8c), 1.),
                    )),
            )
        })
        .children(glow.map(|image| {
            img(image)
                .absolute()
                .rounded_t(px(SHEET_RADIUS))
                .top_0()
                .left_0()
                .w_full()
                .h(px(GLOW * 4.2))
                .object_fit(ObjectFit::Fill)
                .opacity(1.)
        }))
        // Darkens the centre so the corners keep their colour; the vertical fade goes over it.
        .child(
            div()
                .absolute()
                .rounded_tl(px(SHEET_RADIUS))
                .top_0()
                .bottom_0()
                .left_0()
                .w(relative(0.5))
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(rgba(SHEET << 8 | 0x00), 0.),
                    linear_color_stop(rgba(SHEET << 8 | 0xb0), 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .rounded_tr(px(SHEET_RADIUS))
                .top_0()
                .bottom_0()
                .right_0()
                .w(relative(0.5))
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(rgba(SHEET << 8 | 0xb0), 0.),
                    linear_color_stop(rgba(SHEET << 8 | 0x00), 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_t(px(SHEET_RADIUS))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(SHEET << 8 | 0x00), 0.),
                    linear_color_stop(rgba(SHEET << 8 | 0xff), 1.),
                )),
        );
    // Pinned header over the thermal glow (matches Spotify's scroll behavior at 02:55).
    let pinned_banner = div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .items_center()
        .text_center()
        .px(px(20.))
        .pt(px(14.))
        .pb(px(12.))
        .child(
            TypeRole::Display
                .apply(div(), px(300.))
                .text_size(px(30.))
                .line_height(px(34.))
                .text_color(rgb(color))
                .child(title),
        )
        .child(
            TypeRole::Body
                .apply(div(), px(300.))
                .pt(px(4.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(color))
                .child(period),
        );
    let intro_copy = div()
        .w_full()
        .flex()
        .justify_center()
        .text_center()
        .px(px(12.))
        .pt(px(14.))
        .pb(px(18.))
        .child(
            div()
                .w(relative(0.92))
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(rgb(WHITE))
                .child(description),
        );
    let header = div()
        .flex()
        .items_center()
        .pt(px(12.))
        .pb(px(10.))
        .text_size(px(11.))
        .text_color(rgba(0xfaf9f699))
        .child(div().w(px(30.)).flex_shrink_0().child("n.º"))
        .child(div().flex_1().min_w_0().child(column))
        .child(div().flex_shrink_0().child(counted));
    let rows = entries
        .into_iter()
        .zip(covers)
        .enumerate()
        .map(|(index, (entry, cover))| {
            let grow = open.and_then(|(row, grow)| (row == index).then_some(grow));
            let is_current = entry
                .song
                .as_deref()
                .is_some_and(|id| current_song.as_deref() == Some(id));
            row(
                RowProps {
                    index,
                    kind,
                    entry,
                    cover,
                    grow,
                    is_current,
                    is_playing: is_current && is_playing && !muted,
                    muted,
                    eq,
                },
                cx,
            )
        });
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(band)
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .opacity(fade)
                .child(pinned_banner)
                .child(div().h(hairline(scale)).w_full().bg(rgba(0xffffff1f)))
                .child(
                    div()
                        .id("wrapped-drawer-list")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .px(px(16.))
                        .pb(px(28.))
                        .child(intro_copy)
                        .child(div().h(hairline(scale)).w_full().bg(rgba(0xffffff1f)))
                        .child(header)
                        .children(rows),
                ),
        )
}

struct RowProps {
    index: usize,
    kind: DrawerKind,
    entry: Entry,
    cover: Option<Arc<Image>>,
    grow: Option<f32>,
    is_current: bool,
    is_playing: bool,
    muted: bool,
    eq: [f32; 3],
}

fn row(props: RowProps, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    let RowProps {
        index,
        kind,
        entry,
        cover,
        grow,
        is_current,
        is_playing,
        muted,
        eq,
    } = props;
    let color = ink(kind);
    let radius = if kind == DrawerKind::Artists {
        px(COVER / 2.)
    } else {
        px(4.)
    };
    let chevron = bundled_glyph("chevron-down", 14., 0xb3b3b3);
    let chevron = if grow.is_some() {
        chevron.with_transformation(Transformation::rotate(radians(PI)))
    } else {
        chevron
    };
    let monthly = entry.monthly;
    let song_for_row = entry.song.clone();
    let song_for_play = entry.song;
    let group_id = SharedString::from(format!("wrapped-drawer-row-grp-{index}"));

    let cover = CoverArt::from_loaded(cover).or_else(|| {
        let key = song_for_play.as_deref()?;
        if !key.starts_with("demo:") {
            return None;
        }
        Some(CoverArt::Procedural(if kind == DrawerKind::Artists {
            demo_art::demo_avatar(&entry.name)
        } else {
            demo_art::demo_cover(key)
        }))
    });
    // Clicking the cover directly toggles play/pause for this song without toggling the chart.
    let cover_control = div()
        .id(("wrapped-drawer-play", index))
        .relative()
        .flex_shrink_0()
        .cursor_pointer()
        .child(art(cover, px(COVER), px(COVER), radius))
        .when(song_for_play.is_some(), |d| {
            let eq_overlay = is_playing.then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .bg(rgba(0x0000008c))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(2.))
                            .h(px(14.))
                            .children(eq.map(|h| {
                                div()
                                    .w(px(2.5))
                                    .h(px(h))
                                    .rounded_full()
                                    .bg(rgb(color))
                            })),
                    )
            });
            let hover_badge = div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .bg(rgba(0x000000a6))
                .flex()
                .items_center()
                .justify_center()
                .opacity(if is_current && !is_playing { 1. } else { 0. })
                .group_hover(group_id.clone(), |s| s.opacity(1.))
                .child(bundled_glyph(
                    if is_playing { "pause" } else { "play" },
                    15.,
                    WHITE,
                ));
            d.children(eq_overlay)
                .child(hover_badge)
                .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
                    if !event.standard_click() {
                        return;
                    }
                    cx.stop_propagation();
                    let Some(song) = song_for_play.clone() else {
                        return;
                    };
                    if let Some(story) = app.wrapped_story.clone() {
                        story.update(cx, |story, cx| {
                            story.set_drawer_song(&song);
                            cx.notify();
                        });
                    }
                    app.dispatch(
                        surco_engine::UiAction::Clicked {
                            id: format!("wrapped-toggle:{song}"),
                        },
                        cx,
                    );
                }))
        });

    div()
        .id(("wrapped-drawer-row", index))
        .group(group_id)
        .flex()
        .flex_col()
        .cursor_pointer()
        // Tapping the row unfolds its 12-month pill chart and previews the song (if unmuted).
        .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
            if !event.standard_click() {
                return;
            }
            let Some(story) = app.wrapped_story.clone() else {
                return;
            };
            let unfolded = story.update(cx, |story, cx| {
                cx.notify();
                story.drawer_mut().is_some_and(|drawer| {
                    drawer.expanded = match drawer.expanded {
                        Some((row, _)) if row == index => None,
                        _ => Some((index, Instant::now())),
                    };
                    drawer.expanded.is_some()
                })
            });
            if !muted {
                if let Some(song) = song_for_row.clone().filter(|_| unfolded) {
                    story.update(cx, |story, _| story.set_drawer_song(&song));
                    app.dispatch(
                        surco_engine::UiAction::Clicked {
                            id: format!("wrapped-song:{song}"),
                        },
                        cx,
                    );
                }
            }
        }))
        .child(
            div()
                .h(px(58.))
                .flex()
                .items_center()
                .child(
                    div()
                        .w(px(30.))
                        .flex_shrink_0()
                        .text_size(px(13.))
                        .font_weight(if is_current {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgb(if is_current { color } else { WHITE }))
                        .child((index + 1).to_string()),
                )
                .child(cover_control)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .pl(px(12.))
                        .gap(px(2.))
                        .text_left()
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(rgb(if is_current { color } else { WHITE }))
                                .truncate()
                                .child(entry.name),
                        )
                        .children(entry.detail.map(|detail| {
                            div()
                                .text_size(px(12.))
                                .text_color(rgba(0xfaf9f699))
                                .truncate()
                                .child(detail)
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .pl_2()
                        .flex_shrink_0()
                        .child(
                            div()
                                .text_size(px(15.))
                                .text_color(rgb(WHITE))
                                .child(grouped(entry.plays)),
                        )
                        .child(chevron),
                ),
        )
        .children(grow.map(|grow| chart(&monthly, color, grow)))
}

/// Twelve month slots: a dark circle for an idle month, otherwise a pill scaled to the peak month.
fn chart(monthly: &[u32; 12], color: u32, grow: f32) -> Div {
    let peak = monthly.iter().copied().max().unwrap_or(0);
    let peak_index = (peak > 0)
        .then(|| monthly.iter().position(|&count| count == peak))
        .flatten();
    let slots = (0..12).map(|month| {
        let count = monthly[month];
        let peak_month = peak_index == Some(month);
        let label = (count > 0).then(|| {
            div()
                .h(px(14.))
                .text_size(px(11.))
                .line_height(px(14.))
                .font_weight(FontWeight::NORMAL)
                .text_color(if peak_month {
                    rgb(color)
                } else {
                    rgba(0xfaf9f6b3)
                })
                .opacity(grow)
                .child(grouped(count as u64))
        });
        let pill = if count == 0 {
            div()
                .size(px(IDLE_DOT))
                .rounded_full()
                .bg(rgb(0x2e2e2e))
                .opacity(1.)
        } else {
            div()
                .w(px(PILL))
                .h(px((bar_height(count, peak) * grow).max(IDLE_DOT * grow)))
                .rounded_full()
                .bg(rgb(if peak_month {
                    lighten(color, 0.12)
                } else {
                    darken(color, 0.32)
                }))
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .h(px(MAX_BAR + 20.))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .items_center()
                    .gap(px(4.))
                    .children(label)
                    .child(pill),
            )
            .child(
                div()
                    .relative()
                    .h(px(18.))
                    .w_full()
                    .flex()
                    .justify_center()
                    .items_center()
                    .children(peak_month.then(|| {
                        div()
                            .whitespace_nowrap()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(rgb(color))
                            .opacity(grow)
                            .child(MONTHS[month])
                    })),
            )
    });
    div()
        .w_full()
        .pl(px(30.))
        .pr(px(4.))
        .pt_1()
        .pb(px(16.))
        .flex()
        .gap(px(4.))
        .children(slots)
}

/// A pill's height: proportional to its plays against the peak month, between `PILL` and `MAX_BAR`.
fn bar_height(count: u32, peak: u32) -> f32 {
    if peak == 0 {
        return PILL;
    }
    (MAX_BAR * count as f32 / peak as f32).clamp(PILL, MAX_BAR)
}

/// Mixes a palette color toward white by `amount`, for the peak month.
fn lighten(color: u32, amount: f32) -> u32 {
    let channel = |shift: u32| {
        let value = ((color >> shift) & 0xff) as f32;
        (value + (255. - value) * amount).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | (channel(0))
}

/// Mixes a palette color toward black by `amount`, for the non-peak months.
fn darken(color: u32, amount: f32) -> u32 {
    let channel = |shift: u32| {
        let value = ((color >> shift) & 0xff) as f32;
        (value * (1. - amount)).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | (channel(0))
}

/// The period from 1 January to the cutoff day, in Spanish.
fn period_label(report: &WrappedReport) -> String {
    let (_, _, cutoff) = report.period.bounds();
    Local
        .timestamp_opt(cutoff, 0)
        .single()
        .map_or_else(String::new, |day| period_text(day.day(), day.month()))
}

fn period_text(day: u32, month: u32) -> String {
    format!("1 de enero – {day} de {}", MONTHS[month as usize - 1])
}

#[cfg(test)]
mod tests {
    use super::super::slides::grouped;
    use super::{bar_height, darken, period_text, MAX_BAR, PILL};

    #[test]
    fn month_bars_scale_with_the_peak_between_the_min_and_max() {
        assert_eq!(bar_height(100, 100), MAX_BAR);
        assert_eq!(bar_height(50, 100), 38.);
        assert_eq!(bar_height(1, 100), PILL);
    }

    #[test]
    fn darken_mixes_toward_black() {
        assert_eq!(darken(0xffffff, 0.5), 0x808080);
        assert_eq!(darken(0xf08a80, 0.), 0xf08a80);
    }

    #[test]
    fn the_period_reads_in_spanish() {
        assert_eq!(period_text(7, 12), "1 de enero – 7 de diciembre");
    }

    #[test]
    fn counts_group_thousands_with_dots() {
        assert_eq!(grouped(1_592), "1.592");
        assert_eq!(grouped(999), "999");
    }
}
