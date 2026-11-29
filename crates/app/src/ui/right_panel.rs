//! Spotify / Surco Right Sidebar:
//! - Collapsed `PeekPanel` sliver showing a dimmed slice of the live Now Playing panel with hover `<` chevron
//! - Expanded Now Playing panel with a persistent context header, full-bleed video with scrims,
//!   clickable title/artist, Share, and Like,
//!   5-line focus-dimmed Lyrics preview card, 3:2 full-bleed "About the artist" photo card with subscribers & bio,
//!   and "Next in queue" card
//! - Queue view with Now Playing + Up Next + Clear Queue
//! - Listen-together activity: the room's people, what they play, and its chat

use std::time::{Duration, Instant};

use gpui_kit::{
    component::{input::Input, scroll::ScrollableElement, Placement},
    prelude::*,
    *,
};
use surco_engine::room::{Phase, Said};
use surco_engine::state::large_cover;
use surco_engine::{i18n, UiAction};

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn_at, with_tooltip};
use crate::theme::{
    encore, ACCENT_AVATAR, BG_ELEVATED, BG_HOVER, BG_SURFACE, CONTROL_RADIUS, PANEL_RADIUS,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

use super::modals::{localization_args, localized};
use super::{button, cover, pane, text};

const PEEK_WIDTH: f32 = 36.0;
const PANEL_HEADER_H: f32 = 56.0;
const ABOUT_WORDS: usize = 150;
const LYRICS_CARD_H: f32 = 214.0;

const MEDIA_INSET: f32 = 16.;
const TITLE_GAP: f32 = 8.;
const SHARE_SIZE: f32 = 28.;
const LIKE_SIZE: f32 = 30.;
const TITLE_SIZE: f32 = 22.;
const TITLE_HEIGHT: f32 = 26.;
const MARQUEE_PAUSE: f32 = 0.75;
const MARQUEE_SPEED: f32 = 36.;

/// Hover-revealed "Show more" pill geometry for the Lyrics preview card:
/// glides upward 8px while fading in (matching Spotify's Now Playing Lyrics preview);
/// stays visible when reduced motion is enabled.
fn lyrics_show_more_state(hover: f32, motion: bool) -> (f32, f32) {
    if !motion {
        return (1.0, 16.0);
    }
    let progress = hover.clamp(0.0, 1.0);
    (progress, 8.0 + 8.0 * progress)
}

fn marquee_distance(title: f32, available: f32, motion: bool) -> Option<f32> {
    (motion && available > 0. && title > available).then_some(title - available)
}

fn marquee_offset(elapsed: f32, leg: f32, distance: f32) -> f32 {
    let half = MARQUEE_PAUSE + leg;
    let elapsed = elapsed % (2. * half);
    let progress = ((elapsed % half - MARQUEE_PAUSE) / leg).clamp(0., 1.);
    let glide = progress * progress * (3. - 2. * progress);
    distance * if elapsed < half { glide } else { 1. - glide }
}

fn now_playing_title(
    title: SharedString,
    available: f32,
    motion: bool,
    is_peek: bool,
    window: &Window,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let distance = if motion && !is_peek {
        let mut font = window.text_style().font();
        font.weight = FontWeight::BOLD;
        let run = TextRun {
            len: title.len(),
            font,
            color: rgb(TEXT_PRIMARY).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(title.clone(), px(TITLE_SIZE), &[run], None);
        marquee_distance(f32::from(line.width), available, motion)
    } else {
        None
    };

    let label = div()
        .id(if is_peek { "peek-album" } else { "panel-album" })
        .cursor_pointer()
        .text_size(px(TITLE_SIZE))
        .line_height(px(TITLE_HEIGHT))
        .font_weight(FontWeight::BOLD)
        .when(!is_peek, |d| {
            d.hover(|s| s.underline()).on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: "now-album".into() }, cx);
            }))
        });

    if let Some(distance) = distance {
        let leg = (distance / MARQUEE_SPEED).max(0.5);
        let period = 2. * (MARQUEE_PAUSE + leg);
        let animation = Animation::new(Duration::from_secs_f32(period)).repeat();
        let id = format!("title-marquee:{title}");
        label.relative().h(px(TITLE_HEIGHT)).overflow_hidden().child(
            div()
                .absolute()
                .top_0()
                .whitespace_nowrap()
                .child(title)
                .with_animation(id, animation, move |el, progress| {
                    el.left(px(-marquee_offset(progress * period, leg, distance)))
                }),
        )
    } else {
        label.truncate().child(title)
    }
}

fn card_tint(bg: Rgba, id: &str, app: &SurcoApp) -> Rgba {
    let highlight = (encore::BACKGROUND_TINTED_BASE & 0xff) as f32 / 255.;
    let tint = highlight * app.card_hover_progress(id, Instant::now());
    Rgba {
        r: bg.r + (1. - bg.r) * tint,
        g: bg.g + (1. - bg.g) * tint,
        b: bg.b + (1. - bg.b) * tint,
        a: bg.a,
    }
}

fn hover_card(card: Div, id: &'static str, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    card.id(id)
        .overflow_hidden()
        .on_hover(cx.listener(move |app, entered: &bool, _, cx| app.set_card_hover(id, *entered, cx)))
}

pub(super) fn render(
    app: &mut SurcoApp,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    let now = Instant::now();
    let slide = app.bridge.state.panel_slide.value(now);
    let target_w = app.bridge.state.right_width.min(width * 0.30).max(280.);

    // Collapsed PeekPanel sliver: shows a dimmed, non-interactive slice of the live panel
    // along the right edge with a centered `<` button that expands it smoothly.
    if !app.bridge.state.panel_open && slide < 0.05 {
        let preview = render_now_playing_body(app, target_w, window, cx, true);
        return Some(
            pane()
                .w(px(PEEK_WIDTH))
                .flex_shrink_0()
                .relative()
                .child(
                    div()
                        .id("panel-peek-sliver")
                        .size_full()
                        .overflow_hidden()
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.dispatch(UiAction::Clicked { id: "toggle-panel-open".into() }, cx);
                        }))
                        .child(div().w(px(target_w)).h_full().opacity(0.28).child(preview))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .bg(linear_gradient(
                                    90.0,
                                    linear_color_stop(rgba(0x121212AA), 0.0),
                                    linear_color_stop(rgba(0x121212E6), 1.0),
                                ))
                                .hover(|s| s.bg(rgba(0x1F1F1FCC)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon_btn_at(
                                    "toggle-panel-open",
                                    "chevron-left",
                                    text("desktop-show-now-playing"),
                                    Placement::Left,
                                    16.,
                                    30.,
                                    false,
                                    false,
                                    cx,
                                )),
                        ),
                ),
        );
    }

    let panel_width = (PEEK_WIDTH + (target_w - PEEK_WIDTH) * slide).max(PEEK_WIDTH);

    if app.bridge.state.activity_open {
        return Some(
            pane()
                .w(px(panel_width))
                .flex_shrink_0()
                .child(render_activity_panel(app, window, cx)),
        );
    }

    if app.bridge.state.queue_open {
        return Some(
            pane()
                .w(px(panel_width))
                .flex_shrink_0()
                .child(render_queue_panel(app, cx)),
        );
    }

    let Some(track) = app.bridge.state.current().cloned() else {
        return Some(
            pane()
                .w(px(panel_width))
                .flex_shrink_0()
                .child(
                    div()
                        .h(px(PANEL_HEADER_H))
                        .px_4()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_base().font_weight(FontWeight::BOLD).child(text("desktop-now-playing")))
                        .child(icon_btn_at(
                            "toggle-panel",
                            "panel-right",
                            text("desktop-hide-panel"),
                            Placement::Bottom,
                            16.,
                            30.,
                            false,
                            false,
                            cx,
                        )),
                )
                .child(
                    div()
                        .px_4()
                        .py_6()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(text("desktop-nothing-playing")),
                ),
        );
    };

    let video_active = app.bridge.state.screening().is_some();
    let clips_on = app.bridge.state.settings.clips;
    let album_context = track.album_id.as_ref().zip(track.album.as_deref());
    let (context_label, context_action) = match album_context {
        Some((_, label)) if !label.trim().is_empty() => (label.to_owned(), "now-album"),
        _ => (track.artist.clone(), "now-artist"),
    };
    let (footage_icon, footage_tip) = if clips_on {
        ("picture", text("desktop-show-cover"))
    } else {
        ("video", text("desktop-show-video"))
    };

    const PANEL_HOVER_ID: &str = "right-panel-chrome";
    let panel_hover = app.card_hover_progress(PANEL_HOVER_ID, Instant::now());
    let chrome_opacity = if app.bridge.state.motion {
        0.55 + 0.45 * panel_hover
    } else {
        1.0
    };

    let scrollable_body = render_now_playing_body(app, target_w, window, cx, false);

    let floating_header = div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(PANEL_HEADER_H))
        .rounded_t(px(PANEL_RADIUS))
        .px_3()
        .when(video_active, |d| {
            d.bg(linear_gradient(
                180.0,
                linear_color_stop(rgba(0x121212E8), 0.),
                linear_color_stop(rgba(0x12121200), 1.),
            ))
        })
        .when(!video_active, |d| {
            d.bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(BG_SURFACE), 0.),
                linear_color_stop(rgba(0x121212E6), 1.),
            ))
        })
        .flex()
        .items_center()
        .gap_2()
        .child(div().opacity(chrome_opacity).child(icon_btn_at(
            "toggle-panel",
            "panel-right",
            text("desktop-hide-panel"),
            Placement::Bottom,
            16.,
            30.,
            false,
            false,
            cx,
        )))
        .child(
            with_tooltip(
                div()
                    .id("panel-context")
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .hover(|s| s.underline())
                    .truncate()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: context_action.into() }, cx);
                    }))
                    .child(context_label.clone()),
                context_label,
            ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .flex_shrink_0()
                .invisible()
                .group_hover("now-playing-panel", |s| s.visible())
                .opacity(chrome_opacity)
                .child(icon_btn_at(
                    "cover-clips",
                    footage_icon,
                    footage_tip,
                    Placement::Bottom,
                    16.,
                    28.,
                    clips_on,
                    false,
                    cx,
                ))
                .child(panel_track_menu(cx))
                .child(icon_btn_at(
                    "cinema",
                    "fullscreen",
                    "Cinema",
                    Placement::Bottom,
                    15.,
                    28.,
                    false,
                    false,
                    cx,
                )),
        );

    Some(
        pane()
            .w(px(panel_width))
            .flex_shrink_0()
            .child(
                div()
                    .id("right-panel-shell")
                    .group("now-playing-panel")
                    .relative()
                    .size_full()
                    .on_hover(cx.listener(|app, entered: &bool, _, cx| {
                        app.set_card_hover(PANEL_HOVER_ID, *entered, cx);
                    }))
                    .child(
                        div()
                            .id("right-panel-scroll")
                            .size_full()
                            .overflow_y_scrollbar()
                            .child(div().w(px(target_w)).child(scrollable_body)),
                    )
                    .child(floating_header),
            ),
    )
}

fn panel_track_menu(cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    with_tooltip(
        div()
            .id("panel-track-menu")
            .size(px(28.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    app.open_menu_at("more:current".into(), event.position, cx);
                }),
            )
            .child(glyph("more", 16., TEXT_PRIMARY)),
        text("common-song-options"),
    )
}

fn render_now_playing_body(
    app: &mut SurcoApp,
    width: f32,
    window: &Window,
    cx: &mut Context<SurcoApp>,
    is_peek: bool,
) -> Div {
    let Some(track) = app.bridge.state.current().cloned() else {
        return div().p_4().text_sm().text_color(rgb(TEXT_SECONDARY)).child(text("desktop-nothing-playing"));
    };

    let side = (width - 32.).max(180.);
    let video_frame = app.video.frame();
    let has_video = app.bridge.state.screening().is_some();
    let liked = app.bridge.state.is_liked(&track.id);
    let format = app.bridge.state.format_of(&track.id).map(str::to_owned);
    let large = track.artwork_url.as_deref().map(large_cover);
    let image = app
        .cover(large.as_deref())
        .or_else(|| app.cover(track.artwork_url.as_deref()));

    // Two fixed-size action buttons and their gaps share the inset media row.
    let available = width - 2. * MEDIA_INSET - 2. * TITLE_GAP - SHARE_SIZE - LIKE_SIZE;
    let title_block = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(TITLE_GAP))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(now_playing_title(
                    track.title.into(),
                    available,
                    app.bridge.state.motion,
                    is_peek,
                    window,
                    cx,
                ))
                .child(
                    div()
                        .id(if is_peek { "peek-artist" } else { "panel-artist" })
                        .cursor_pointer()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .hover(|s| s.underline().text_color(rgb(TEXT_PRIMARY)))
                        .truncate()
                        .when(!is_peek, |d| {
                            d.on_click(cx.listener(|app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: "now-artist".into() }, cx);
                            }))
                        })
                        .child(track.artist.clone()),
                ),
        )
        .when(!is_peek, |d| {
            d.child(icon_btn_at(
                "now-share",
                "share-2",
                text("desktop-share"),
                Placement::Top,
                16.,
                SHARE_SIZE,
                false,
                false,
                cx,
            ))
            .child(icon_btn_at(
                "like",
                if liked { "added-circle" } else { "add-circle" },
                if liked { text("desktop-remove-like") } else { text("common-like") },
                Placement::Top,
                16.,
                LIKE_SIZE,
                liked,
                false,
                cx,
            ))
        });

    let clips_on = app.bridge.state.settings.clips;
    let switch_pill = (!is_peek).then(|| {
        let (icon_name, label) = if has_video {
            ("picture", text("desktop-show-cover"))
        } else {
            ("video", text("desktop-show-video"))
        };
        div()
            .id("panel-switch-video")
            .px_4()
            .h(px(32.))
            .rounded_full()
            .bg(rgba(0xFFFFFF12))
            .hover(|s| s.bg(rgba(0xFFFFFF1F)))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_PRIMARY))
            .on_click(cx.listener(|app, _, _, cx| {
                cx.stop_propagation();
                app.dispatch(UiAction::Clicked { id: "cover-clips".into() }, cx);
            }))
            .child(glyph(icon_name, 16., TEXT_PRIMARY))
            .child(label)
    });

    let media = if has_video {
        // Full-bleed tall video from top of panel under floating header with top/bottom scrims
        let vp_h = f32::from(window.viewport_size().height);
        let tall = (width * 1.42).min((vp_h - 140.).max(320.));
        div()
            .relative()
            .w_full()
            .h(px(tall))
            .overflow_hidden()
            .rounded_t(px(PANEL_RADIUS))
            .when(video_frame.is_none() && image.is_none(), |d| d.bg(rgb(BG_ELEVATED)))
            .child(if let Some(frame) = video_frame {
                img(frame).size_full().object_fit(ObjectFit::Cover).rounded_t(px(PANEL_RADIUS)).into_any_element()
            } else if image.is_some() {
                // GPUI does not clip child images to the parent's rounded corners, so round the image itself.
                div()
                    .w_full()
                    .h(px(tall))
                    .children(image.map(|image| img(image).size_full().rounded_t(px(PANEL_RADIUS)).object_fit(ObjectFit::Cover)))
                    .into_any_element()
            } else {
                super::skeleton::shimmer_box("skel:panel-video", relative(1.0).into(), px(tall), PANEL_RADIUS, app.bridge.state.motion)
                    .into_any_element()
            })
            .child(
                div()
                    .absolute()
                    .top(px(if is_peek { 0. } else { PANEL_HEADER_H }))
                    .left_0()
                    .right_0()
                    .h(px(44.))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x00000099), 0.0),
                        linear_color_stop(rgba(0x00000000), 1.0),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(width * 0.56))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x12121200), 0.0),
                        linear_color_stop(rgb(BG_SURFACE), 1.0),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .p(px(MEDIA_INSET))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2p5()
                    .children(switch_pill)
                    .child(title_block),
            )
    } else {
        // Cover view: Switch-to-video pill sits in its own row between the cover and the title
        div()
            .pt(px(PANEL_HEADER_H))
            .px(px(MEDIA_INSET))
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .id(if is_peek { "peek-cover" } else { "panel-cover" })
                    .relative()
                    .cursor_pointer()
                    .rounded(px(PANEL_RADIUS))
                    .overflow_hidden()
                    .when(!is_peek, |d| {
                        d.on_click(cx.listener(|app, _, _, cx| {
                            app.dispatch(UiAction::Clicked { id: "now-album".into() }, cx);
                        }))
                    })
                    .child(
                        div()
                            .size(px(side))
                            .flex_shrink_0()
                            .rounded(px(PANEL_RADIUS))
                            // Placeholder fill only: a painted bg behind a loaded cover shows as a rim at the rounded edges.
                            .when(image.is_none(), |d| d.bg(rgb(BG_ELEVATED)))
                            .children(image.map(|image| img(image).size_full().rounded(px(PANEL_RADIUS)).object_fit(ObjectFit::Cover))),
                    ),
            )
            .children(switch_pill.filter(|_| !clips_on).map(|pill| pill.self_start()))
            .child(title_block)
            .children(format.map(|fmt| div().text_xs().text_color(rgb(TEXT_MUTED)).child(fmt)))
    };

    let mut sections = div().flex().flex_col().gap_4().pb_5().child(media);

    if is_peek {
        return sections;
    }

    // 1. Inline 5-line focus-dimmed Lyrics preview card (exact `view.rs:3757-3778`)
    if let Some(card) = lyrics_preview_card(app, cx) {
        sections = sections.child(div().px_4().child(card));
    }

    // 2. Full-bleed 3:2 "About the artist" photo card (exact `view.rs:3794-3824`)
    if let Some(card) = about_artist_card(app, side, cx) {
        sections = sections.child(div().px_4().child(card));
    }

    // 3. "Next in queue" card (exact `view.rs:3780-3791`)
    if let Some(card) = next_up_card(app, cx) {
        sections = sections.child(div().px_4().child(card));
    }

    sections
}

fn lyrics_preview_card(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> Option<Stateful<Div>> {
    const HOVER_ID: &str = "panel-lyrics-preview";
    let lines = app.bridge.state.lines();
    let plain = app.bridge.state.plain_lyrics();
    if lines.is_empty() && plain.is_empty() {
        return None;
    }

    let (base_r, base_g, base_b) = app
        .bridge
        .state
        .current()
        .and_then(|t| t.artwork_url.as_ref())
        .and_then(|u| app.bridge.state.tints.get(u))
        .map_or((0x24u32, 0x24u32, 0x24u32), |c| {
            // Deepen cover tint for crisp white lyric contrast (matching Spotify f_025)
            (
                (u32::from(c.r) * 45) / 100,
                (u32::from(c.g) * 45) / 100,
                (u32::from(c.b) * 45) / 100,
            )
        });
    let card_rgb = (base_r << 16) | (base_g << 8) | base_b;
    let card_bg = rgb(card_rgb);
    let hover = app.card_hover_progress(HOVER_ID, Instant::now());
    let (btn_opacity, btn_bottom) = lyrics_show_more_state(hover, app.bridge.state.motion);

    let (preview_label, show_more) = match surco_engine::i18n::current() {
        surco_engine::i18n::Language::English => ("Lyrics preview", "Show more"),
        surco_engine::i18n::Language::Spanish => ("Vista previa de la letra", "Ver más"),
    };

    let mut content = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .child(preview_label),
        );

    if !lines.is_empty() {
        let sung = app.bridge.state.active_line().unwrap_or(0);
        let start = sung.saturating_sub(1);
        for (idx, line) in lines.iter().enumerate().skip(start).take(4) {
            let dist = idx as i64 - sung as i64;
            let opacity = match dist {
                0 => 1.0,
                1 => 0.65,
                2.. => 0.40,
                _ => 0.48,
            };
            content = content.child(
                div()
                    .text_base()
                    .line_height(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .opacity(opacity)
                    .child(if line.text.trim().is_empty() {
                        "♪".to_owned()
                    } else {
                        line.text.clone()
                    }),
            );
        }
    } else {
        for line in plain.iter().take(4) {
            if !line.trim().is_empty() {
                content = content.child(
                    div()
                        .text_base()
                        .line_height(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(line.clone()),
                );
            }
        }
    }

    let fade_top = rgba((card_rgb << 8) | 0x00);
    let fade_bottom = rgba((card_rgb << 8) | 0xF2);

    let card = div()
        .relative()
        .h(px(LYRICS_CARD_H))
        .p_4()
        .rounded(px(PANEL_RADIUS))
        .bg(card_tint(card_bg, HOVER_ID, app))
        .overflow_hidden()
        .child(content)
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(72.))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(fade_top, 0.0),
                    linear_color_stop(fade_bottom, 1.0),
                )),
        )
        .when(btn_opacity > 0.01, |d| {
            d.child(
                div()
                    .id("lyrics-card-open")
                    .absolute()
                    .right_4()
                    .bottom(px(btn_bottom))
                    .opacity(btn_opacity)
                    .px_4()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(rgb(0xFFFFFF))
                    .text_color(rgb(0x000000))
                    .hover(|s| s.bg(rgb(0xF0F0F0)))
                    .shadow_md()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "lyrics".into() }, cx);
                    }))
                    .child(show_more),
            )
        });

    Some(hover_card(card, HOVER_ID, cx))
}

fn about_artist_card(app: &mut SurcoApp, width: f32, cx: &mut Context<SurcoApp>) -> Option<Stateful<Div>> {
    const HOVER_ID: &str = "panel-about-artist";
    let card_bg = card_tint(rgb(BG_ELEVATED), HOVER_ID, app);
    let (artist, words) = app.bridge.state.about_artist()?.clone();
    let followed = app.bridge.state.is_followed(&artist);
    let art = app.cover(artist.artwork_url.as_deref());
    let photo_h = (width * 2.0 / 3.0).round();

    let quoted = words.as_deref().map(str::trim).filter(|w| !w.is_empty()).map(|w| {
        match w.char_indices().nth(ABOUT_WORDS) {
            Some((end, _)) => format!(
                "{}…",
                w[..end]
                    .rsplit_once(char::is_whitespace)
                    .map_or(&w[..end], |(kept, _)| kept)
            ),
            None => w.to_owned(),
        }
    });

    let top_media = if let Some(photo) = art {
        div()
            .id("about-picture")
            .relative()
            .w_full()
            .h(px(photo_h))
            .overflow_hidden()
            .cursor_pointer()
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: "about-artist".into() }, cx);
            }))
            .child(img(photo).size_full().object_fit(ObjectFit::Cover))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(photo_h * 0.42))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x0000008C), 0.0),
                        linear_color_stop(rgba(0x00000000), 1.0),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top_3()
                    .left_4()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(text("common-artist")),
            )
            .into_any_element()
    } else {
        div()
            .px_4()
            .pt_4()
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .child(text("common-artist"))
            .into_any_element()
    };

    let card = div().rounded(px(PANEL_RADIUS)).bg(card_bg);
    Some(
        hover_card(card, HOVER_ID, cx)
            .flex()
            .flex_col()
            .child(top_media)
            .child(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .id("about-artist-name")
                            .cursor_pointer()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .hover(|s| s.underline())
                            .truncate()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: "about-artist".into() }, cx);
                            }))
                            .child(artist.name),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_SECONDARY))
                                    .child(artist.subscribers.unwrap_or_default()),
                            )
                            .child(crate::ui::follow_pill(
                                "about-follow-pill",
                                "about-follow",
                                followed,
                                app,
                                cx,
                            )),
                    )
                    .children(quoted.map(|q| div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(q))),
            ),
    )
}

fn next_up_card(app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Option<Div> {
    let next = app.bridge.state.player.upcoming.first()?.clone();
    let art = app.cover(next.artwork_url.as_deref());
    Some(
        div()
            .p_4()
            .rounded(px(PANEL_RADIUS))
            .bg(rgb(BG_ELEVATED))
            .flex()
            .flex_col()
            .gap_2p5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT_SECONDARY))
                            .child(text("common-next-song").to_uppercase()),
                    )
                    .child(
                        div()
                            .id("next-queue-link")
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT_SECONDARY))
                            .hover(|s| s.underline().text_color(rgb(TEXT_PRIMARY)))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: "next-queue".into() }, cx);
                            }))
                            .child(text("desktop-queue")),
                    ),
            )
            .child(
                div()
                    .id("next-up-preview")
                    .p_1p5()
                    .rounded(px(CONTROL_RADIUS))
                    .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "upcoming:0".into() }, cx);
                    }))
                    .child(cover(art, px(40.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(next.title))
                            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).truncate().child(next.artist)),
                    ),
            ),
    )
}

fn render_queue_panel(app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    let header = div()
        .h(px(PANEL_HEADER_H))
        .px_4()
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_base().font_weight(FontWeight::BOLD).child(text("desktop-queue")))
        .child(icon_btn_at(
            "toggle-panel",
            "panel-right",
            text("desktop-hide-panel"),
            Placement::Bottom,
            16.,
            30.,
            false,
            false,
            cx,
        ));

    let mut body = div().px_4().pb_4().flex().flex_col().gap_3();

    if let Some(current) = app.bridge.state.current().cloned() {
        let art = app.cover(current.artwork_url.as_deref());
        body = body
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(text("desktop-now-playing")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .p_2()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(cover(art, px(40.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(encore::TEXT_BRIGHT_ACCENT))
                                    .truncate()
                                    .child(current.title),
                            )
                            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).truncate().child(current.artist)),
                    ),
            );
    }

    let upcoming = app.bridge.state.player.upcoming.clone();
    body = body.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(text("common-next-song")),
            )
            .when(!upcoming.is_empty(), |d| d.child(button("queue-clear", text("common-clear"), cx))),
    );

    if upcoming.is_empty() {
        body = body.child(div().text_sm().text_color(rgb(TEXT_MUTED)).child(text("desktop-queue-empty")));
    } else {
        for (index, track) in upcoming.iter().enumerate() {
            let art = app.cover(track.artwork_url.as_deref());
            let play_id = format!("upcoming:{index}");
            let remove_id = format!("do:unqueue:upcoming:{index}");
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_1p5()
                    .rounded(px(CONTROL_RADIUS))
                    .hover(|s| s.bg(rgb(BG_HOVER)))
                    .child(
                        div()
                            .id(SharedString::from(format!("q-play:{index}")))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: play_id.clone() }, cx);
                            }))
                            .child(cover(art, px(36.)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_sm().truncate().child(track.title.clone()))
                                    .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).truncate().child(track.artist.clone())),
                            ),
                    )
                    .child(icon_btn_at(
                        remove_id,
                        "close",
                        text("common-remove"),
                        Placement::Left,
                        13.,
                        24.,
                        false,
                        false,
                        cx,
                    )),
            );
        }
    }

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(header)
        .child(div().min_h_0().flex_1().overflow_y_scrollbar().child(body))
}

/// Listen-together activity, in Spotify's "Listening activity" layout: the room's people, what they
/// play, and its chat. The body unrolls from the top when the panel opens.
fn render_activity_panel(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let reduce_motion = app.bridge.state.settings.reduce_motion;
    let room = app.bridge.state.room.clone();
    let header = div()
        .h(px(64.))
        .pl_4()
        .pr_2()
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_base().font_weight(FontWeight::BOLD).text_color(rgb(TEXT_PRIMARY)).child(text("common-together")))
        // Shut from its own header, as the queue is: the same as the bar's toggle, but
        // not the bar's element id, which this button would share.
        .child(icon_btn_at("toggle-panel", "close", text("desktop-hide-panel"), Placement::Bottom, 16., 32., false, false, cx));

    let mut body = div().flex().flex_col();
    match room {
        None => {
            let code = app.bridge.state.room_code.clone();
            let code_input = room_input(app, "room-code", &code, "common-code", window, cx);
            body = body.child(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .child(div().text_base().text_color(rgb(TEXT_PRIMARY)).child(text("common-together-detail")))
                    .child(
                        div()
                            .mt_4()
                            .flex()
                            .flex_col()
                            .child(placeholder_row(1.0))
                            .child(placeholder_row(0.6))
                            .child(placeholder_row(0.3)),
                    )
                    .child(div().mt_6().child(pill("activity-host", "room-host", text("common-together-host-go"), true, true, cx)))
                    .child(
                        div()
                            .mt_6()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().h(px(40.)).px_3().rounded(px(4.)).bg(rgba(0xFFFFFF1A)).flex().items_center().child(code_input))
                            .child(pill("activity-join", "room-join", text("common-together-join-go"), false, !code.is_empty(), cx)),
                    )
                    .when_some(app.bridge.state.room_error.clone(), |d, error| {
                        d.child(div().mt_3().text_sm().text_color(rgb(encore::TEXT_NEGATIVE)).child(error))
                    }),
            );
        }
        Some(room) => {
            let status = match room.phase {
                Phase::Connecting => text("common-together-connecting").to_owned(),
                Phase::Waiting => text("common-together-waiting").to_owned(),
                Phase::Live if room.hosting => localized!("common-together-hosting", relays = room.relays),
                Phase::Live => localized!("common-together-live", relays = room.relays),
                Phase::LostHost => text("common-together-lost").to_owned(),
                Phase::Ended => text("common-together-ended").to_owned(),
            };
            body = body.child(div().px_4().pt_2().pb_2().text_sm().text_color(rgb(TEXT_SECONDARY)).child(status));
            let playing = app.bridge.state.current().map(|track| format!("{} • {}", track.title, track.artist)).unwrap_or_default();
            for member in &room.members {
                let initial = member.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                body = body.child(
                    div()
                        .px_4()
                        .py_2()
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .gap_3()
                        .hover(|s| s.bg(rgba(0xFFFFFF1A)))
                        .child(
                            div()
                                .size(px(48.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(rgb(ACCENT_AVATAR))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .child(initial),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_base()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(TEXT_PRIMARY))
                                                .truncate()
                                                .child(member.name.clone()),
                                        )
                                        .when(member.host, |d| {
                                            d.child(div().flex_shrink_0().text_sm().text_color(rgb(TEXT_SECONDARY)).child(text("common-together-host-tag")))
                                        }),
                                )
                                .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).truncate().child(playing.clone()))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(glyph("music", 16., TEXT_SECONDARY))
                                        .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(room.code.clone())),
                                ),
                        ),
                );
            }

            let chat = app.bridge.state.room_chat.clone();
            let mut lines = div().id("activity-chat-lines").max_h(px(160.)).overflow_y_scroll().flex().flex_col().gap_1();
            if room.chat.is_empty() {
                lines = lines.child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(text("common-together-chat-empty")));
            }
            for line in room.chat {
                let name: &str = if line.mine { text("common-together-you") } else { &line.name };
                lines = lines.child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(match line.said {
                    Said::Joined => localized!("common-together-joined", name = name),
                    Said::Suggested => localized!("common-together-suggested", name = name, title = line.text),
                    Said::Chat | Said::Reacted => format!("{name}: {}", line.text),
                }));
            }
            let chat_input = room_input(app, "room-chat", &chat, "common-together-chat-placeholder", window, cx);
            body = body
                .child(
                    div()
                        .px_4()
                        .pt_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_sm().font_weight(FontWeight::BOLD).child(text("common-together-chat")))
                        .child(lines)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().flex_1().min_w_0().h(px(40.)).px_3().rounded(px(4.)).bg(rgba(0xFFFFFF1A)).flex().items_center().child(chat_input))
                                .child(pill("activity-send", "room-send", text("common-together-send"), true, !chat.trim().is_empty(), cx)),
                        ),
                )
                .child(
                    div()
                        .px_4()
                        .py_4()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(icon_btn_at("room-invite", "share-2", text("common-together-invite"), Placement::Bottom, 16., 32., false, false, cx))
                        .child(pill("activity-copy", "room-copy", text("common-together-copy"), false, true, cx))
                        .child(pill("activity-leave", "room-leave", text("common-together-leave"), false, true, cx)),
                );
        }
    }

    // Spotify's reveal: the body grows from zero height while it fades in, anchored at the top.
    // The cap grows to the window height, so the unroll is visible before the body is laid out.
    // The height cap is lifted once the reveal lands, so a long body is never clipped.
    let reveal_h = f32::from(window.viewport_size().height);
    let reveal = div().flex().flex_col().overflow_hidden().child(body);
    let reveal = if reduce_motion {
        reveal.into_any_element()
    } else {
        reveal
            .with_animation(
                "activity-reveal",
                Animation::new(Duration::from_millis(400)).with_easing(gpui_kit::base::animation::cubic_bezier(0.4, 0., 0.6, 1.)),
                move |el, t| el.opacity(t).when(t < 1., |el| el.max_h(px(t * reveal_h))),
            )
            .into_any_element()
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(header)
        .child(div().min_h_0().flex_1().overflow_y_scrollbar().child(reveal))
}

/// A Spotify pill: white with black text for the lead action, outlined for the rest. Its element
/// id is its own, so the same action can sit in two places at once.
fn pill(elem: &'static str, action: &'static str, label: &'static str, lead: bool, enabled: bool, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    let pill = div()
        .id(elem)
        .h(px(32.))
        .px_4()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .child(label);
    let pill = if lead {
        pill.bg(rgb(0xFFFFFF)).text_color(rgb(0x000000))
    } else {
        pill.border_1().border_color(rgb(0x7C7C7C)).text_color(rgb(0xFFFFFF))
    };
    if !enabled {
        return pill.opacity(0.4);
    }
    pill.cursor_pointer().on_click(cx.listener(move |app, _, _, cx| {
        app.dispatch(UiAction::Clicked { id: action.to_owned() }, cx);
    }))
}

/// A room's code or chat field, on the translucent well the Spotify inputs sit in.
fn room_input(app: &mut SurcoApp, id: &str, value: &str, placeholder: &str, window: &mut Window, cx: &mut Context<SurcoApp>) -> Input {
    let entity = app.text_input(id, value, text(placeholder), window, cx);
    if app.bridge.state.focus.as_deref() == Some(id) {
        app.bridge.state.focus.take();
        entity.focus_handle(cx).focus(window, cx);
    }
    Input::new(&entity).appearance(false)
}

/// A placeholder row of the empty activity: a disc and two bars, dimmed by its place in the list.
fn placeholder_row(opacity: f32) -> Div {
    const GREY: u32 = 0x2A2A2A;
    div()
        .h(px(56.))
        .flex()
        .items_center()
        .gap_3()
        .opacity(opacity)
        .child(div().size(px(40.)).flex_shrink_0().rounded_full().bg(rgb(GREY)))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().h(px(12.)).w(relative(0.6)).rounded(px(6.)).bg(rgb(GREY)))
                .child(div().h(px(12.)).w(relative(0.4)).rounded(px(6.)).bg(rgb(GREY))),
        )
}

#[cfg(test)]
mod marquee_tests {
    use super::{lyrics_show_more_state, marquee_distance, marquee_offset, MARQUEE_PAUSE};

    #[test]
    fn lyrics_show_more_glides_up_on_hover_and_stays_visible_with_reduced_motion() {
        assert_eq!(lyrics_show_more_state(0.0, true), (0.0, 8.0));
        assert_eq!(lyrics_show_more_state(0.5, true), (0.5, 12.0));
        assert_eq!(lyrics_show_more_state(1.0, true), (1.0, 16.0));
        assert_eq!(lyrics_show_more_state(0.0, false), (1.0, 16.0));
    }

    #[test]
    fn only_animated_overflow_travels_the_exact_hidden_width() {
        assert_eq!(marquee_distance(220., 180., true), Some(40.));
        assert_eq!(marquee_distance(220., 180., false), None);
        assert_eq!(marquee_distance(180., 180., true), None);
        assert_eq!(marquee_distance(179., 180., true), None);
        assert_eq!(marquee_distance(220., 0., true), None);
    }

    #[test]
    fn marquee_pauses_before_both_glides() {
        let leg = 2.;
        let distance = 80.;
        let half = MARQUEE_PAUSE + leg;
        for (time, expected) in [
            (0., 0.),
            (MARQUEE_PAUSE, 0.),
            (MARQUEE_PAUSE + 1., 40.),
            (half, 80.),
            (half + MARQUEE_PAUSE, 80.),
            (half + MARQUEE_PAUSE + 1., 40.),
            (2. * half, 0.),
        ] {
            assert_eq!(marquee_offset(time, leg, distance), expected);
        }
    }
}
