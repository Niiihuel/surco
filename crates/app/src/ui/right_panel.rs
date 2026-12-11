//! Spotify / Surco Right Sidebar:
//! - Collapsed `PeekPanel` sliver showing a dimmed slice of the live Now Playing panel with hover `<` chevron
//! - Expanded Now Playing panel with a persistent context header, full-bleed video with scrims,
//!   clickable title/artist, Share, and Like,
//!   5-line focus-dimmed Lyrics preview card, 3:2 full-bleed "About the artist" photo card with subscribers & bio,
//!   and "Next in queue" card
//! - Queue view with Now Playing + Up Next + Clear Queue
//! - Listen-together activity: the room's people, what they play, and its chat

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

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

const PANEL_HEADER_H: f32 = 64.0;
const ABOUT_WORDS: usize = 150;
const LYRICS_CARD_H: f32 = 209.0;

const MEDIA_INSET: f32 = 16.;
const TITLE_GAP: f32 = 8.;
const PANEL_BUTTON_SIZE: f32 = 32.;
const PANEL_ICON_SIZE: f32 = 18.;
const PANEL_HEADER_ACTIONS_WIDTH: f32 = 2. * PANEL_BUTTON_SIZE + 4.;
const PANEL_HEADER_HOVER: &str = "now-playing-header-hover";
const PANEL_SHARE_HOVER: &str = "now-playing-share-hover";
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
        let line = window
            .text_system()
            .shape_line(title.clone(), px(TITLE_SIZE), &[run], None);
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
            d.hover(|s| s.underline())
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "now-album".into(),
                        },
                        cx,
                    );
                }))
        });

    if let Some(distance) = distance {
        let leg = (distance / MARQUEE_SPEED).max(0.5);
        let period = 2. * (MARQUEE_PAUSE + leg);
        let animation = Animation::new(Duration::from_secs_f32(period)).repeat();
        let id = format!("title-marquee:{title}");
        label
            .relative()
            .h(px(TITLE_HEIGHT))
            .overflow_hidden()
            .child(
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
    card.id(id).overflow_hidden().on_hover(
        cx.listener(move |app, entered: &bool, _, cx| app.set_card_hover(id, *entered, cx)),
    )
}

pub(super) fn render(
    app: &mut SurcoApp,
    layout: &super::layout::PanelLayout,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    let now = Instant::now();
    let target_w = layout.right_target;
    let panel_width = layout.right_width;

    // Collapsed PeekPanel sliver: shows a dimmed, non-interactive slice of the live panel
    // along the right edge with a centered `<` button that expands it smoothly.
    if layout.right_peek {
        let preview = render_now_playing_body(app, target_w, window, cx, true);
        return Some(
            pane().w(px(panel_width)).flex_shrink_0().relative().child(
                div()
                    .id("panel-peek-sliver")
                    .size_full()
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(
                            UiAction::Clicked {
                                id: "toggle-panel-open".into(),
                            },
                            cx,
                        );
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
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .child(text("desktop-now-playing")),
                        )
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
    let album_context = track.album_id.as_ref().zip(track.album.as_deref());
    let (context_label, context_action) = match album_context {
        Some((_, label)) if !label.trim().is_empty() => (label.to_owned(), "now-album"),
        _ => (track.artist.clone(), "now-artist"),
    };
    let hover = window.use_keyed_state("now-playing-chrome-hover", cx, |_, _| false);
    let hovered = *hover.read(cx);
    let menu_open = app.bridge.state.menu.as_deref() == Some("current");
    app.set_card_hover(PANEL_HEADER_HOVER, hovered || menu_open, cx);
    app.set_card_hover(PANEL_SHARE_HOVER, hovered, cx);
    let chrome = app.card_hover_progress(PANEL_HEADER_HOVER, now);

    let scrollable_body = render_now_playing_body(app, target_w, window, cx, false);
    let panel_scroll = window
        .use_keyed_state("right-panel-scroll", cx, |_, _| ScrollHandle::default())
        .read(cx)
        .clone();
    // Spotify's header (`.QptzFzK9BPyRaxUswEDy`) lies clear over the clip at the top; once the
    // panel scrolls it takes `#121212` and a `0 6px 10px #0009` shadow, both over 0.5s.
    let scrolled = panel_scroll.offset().y < px(-1.);
    let solid_state = window
        .use_keyed_state("npv-header-solid", cx, |_, _| {
            Rc::new(Cell::new((false, Instant::now())))
        })
        .read(cx)
        .clone();
    if solid_state.get().0 != scrolled {
        solid_state.set((scrolled, Instant::now()));
    }
    let solid = {
        let (on, since) = solid_state.get();
        let t: f32 = if app.bridge.state.settings.reduce_motion {
            1.
        } else {
            (since.elapsed().as_secs_f32() / 0.5).min(1.)
        };
        if t < 1. {
            window.request_animation_frame();
        }
        // CSS `ease` is close to an ease-in-out cubic.
        let eased = if t < 0.5 {
            4. * t * t * t
        } else {
            1. - (-2. * t + 2.).powi(3) / 2.
        };
        if on {
            eased
        } else {
            1. - eased
        }
    };

    let floating_header = div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(PANEL_HEADER_H))
        .rounded_t(px(PANEL_RADIUS))
        .px_4()
        .when(video_active && solid > 0., |d| {
            d.bg(rgb(BG_SURFACE).opacity(solid)).shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.6 * solid),
                offset: point(px(0.), px(6.)),
                blur_radius: px(10.),
                spread_radius: px(0.),
                inset: false,
            }])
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
        .children((chrome > 0.).then(|| {
            div()
                .relative()
                .w(px((PANEL_BUTTON_SIZE + 4.) * chrome))
                .h(px(PANEL_BUTTON_SIZE))
                .flex_shrink_0()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .w(px(PANEL_BUTTON_SIZE + 4.))
                        .pr_1()
                        .opacity(chrome)
                        .child(icon_btn_at(
                            "toggle-panel",
                            "panel-right",
                            text("desktop-hide-panel"),
                            Placement::Bottom,
                            PANEL_ICON_SIZE,
                            PANEL_BUTTON_SIZE,
                            false,
                            false,
                            cx,
                        )),
                )
        }))
        .child(with_tooltip(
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
                    app.dispatch(
                        UiAction::Clicked {
                            id: context_action.into(),
                        },
                        cx,
                    );
                }))
                .child(context_label.clone()),
            context_label,
        ))
        .children((chrome > 0.).then(|| {
            div()
                .relative()
                .w(px(PANEL_HEADER_ACTIONS_WIDTH * chrome))
                .h(px(PANEL_BUTTON_SIZE))
                .flex_shrink_0()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(PANEL_HEADER_ACTIONS_WIDTH))
                        .opacity(chrome)
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(panel_track_menu(cx))
                        .child(icon_btn_at(
                            "cinema",
                            "fullscreen",
                            "Cinema",
                            Placement::Bottom,
                            PANEL_ICON_SIZE,
                            PANEL_BUTTON_SIZE,
                            false,
                            false,
                            cx,
                        )),
                )
        }));

    Some(
        pane().w(px(panel_width)).flex_shrink_0().child(
            div()
                .id("right-panel-shell")
                .relative()
                .size_full()
                .on_hover(cx.listener(move |_, hovered: &bool, _, cx| {
                    hover.update(cx, |show, _| *show = *hovered);
                    cx.notify();
                }))
                .child(
                    div()
                        .id("right-panel-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&panel_scroll)
                        .child(div().w(px(target_w)).child(scrollable_body)),
                )
                // Spotify's panel scrollbar runs from under the header (`top: 64px`).
                .child(
                    div()
                        .absolute()
                        .top(px(PANEL_HEADER_H))
                        .bottom(px(4.))
                        .left_0()
                        .right_0()
                        .child(super::page_scrollbar(
                            "right-panel-scroll-bar",
                            &panel_scroll,
                        )),
                )
                .child(floating_header)
                .child(super::corner_caps()),
        ),
    )
}

fn panel_track_menu(cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    with_tooltip(
        div()
            .id("panel-track-menu")
            .size(px(PANEL_BUTTON_SIZE))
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
            .child(glyph("more", PANEL_ICON_SIZE, TEXT_PRIMARY)),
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
        return div()
            .p_4()
            .text_sm()
            .text_color(rgb(TEXT_SECONDARY))
            .child(text("desktop-nothing-playing"));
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
    let available = width - 2. * MEDIA_INSET - 2. * TITLE_GAP - 2. * PANEL_BUTTON_SIZE;
    let share_reveal = app.card_hover_progress(PANEL_SHARE_HOVER, Instant::now());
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
                        .id(if is_peek {
                            "peek-artist"
                        } else {
                            "panel-artist"
                        })
                        .cursor_pointer()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .hover(|s| s.underline().text_color(rgb(TEXT_PRIMARY)))
                        .truncate()
                        .when(!is_peek, |d| {
                            d.on_click(cx.listener(|app, _, _, cx| {
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: "now-artist".into(),
                                    },
                                    cx,
                                );
                            }))
                        })
                        .child(track.artist.clone()),
                ),
        )
        .when(!is_peek, |d| {
            d.child(
                div()
                    .relative()
                    .size(px(PANEL_BUTTON_SIZE))
                    .flex_shrink_0()
                    .when(share_reveal > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(4. * (1. - share_reveal)))
                                .opacity(share_reveal)
                                .child(icon_btn_at(
                                    "now-share",
                                    "share-2",
                                    text("desktop-share"),
                                    Placement::Top,
                                    PANEL_ICON_SIZE,
                                    PANEL_BUTTON_SIZE,
                                    false,
                                    false,
                                    cx,
                                )),
                        )
                    }),
            )
            .child(icon_btn_at(
                "like",
                if liked { "added-circle" } else { "add-circle" },
                if liked {
                    text("desktop-remove-like")
                } else {
                    text("common-like")
                },
                Placement::Top,
                PANEL_ICON_SIZE,
                PANEL_BUTTON_SIZE,
                liked,
                false,
                cx,
            ))
        });

    let clips_on = app.bridge.state.settings.clips;
    let switch_pill = (!is_peek).then(|| {
        let (icon_name, label) = if clips_on {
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
                app.dispatch(
                    UiAction::Clicked {
                        id: "cover-clips".into(),
                    },
                    cx,
                );
            }))
            .child(glyph(icon_name, 16., TEXT_PRIMARY))
            .child(label)
    });

    let media = if has_video {
        // Full-bleed tall video from top of panel under floating header with top/bottom scrims
        let vp_h = f32::from(window.viewport_size().height);
        // Spotify's clip runs ~1.27 times the panel's width, from the panel's top under its header.
        let tall = (width * 1.27).min((vp_h - 140.).max(320.));
        div()
            .relative()
            .w_full()
            .h(px(tall))
            .overflow_hidden()
            .rounded_t(px(PANEL_RADIUS))
            .when(video_frame.is_none() && image.is_none(), |d| {
                d.bg(rgb(BG_ELEVATED))
            })
            .child(if let Some(frame) = video_frame {
                img(frame)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_t(px(PANEL_RADIUS))
                    .into_any_element()
            } else if image.is_some() {
                // GPUI does not clip child images to the parent's rounded corners, so round the image itself.
                div()
                    .w_full()
                    .h(px(tall))
                    .children(image.map(|image| {
                        img(image)
                            .size_full()
                            .rounded_t(px(PANEL_RADIUS))
                            .object_fit(ObjectFit::Cover)
                    }))
                    .into_any_element()
            } else {
                super::skeleton::shimmer_box(
                    "skel:panel-video",
                    relative(1.0).into(),
                    px(tall),
                    PANEL_RADIUS,
                    app.bridge.state.motion,
                )
                .into_any_element()
            })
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
                    // Spotify shows no switch over a playing clip; ours waits for the pointer.
                    .children(
                        switch_pill
                            .filter(|_| share_reveal > 0.)
                            .map(|pill| pill.opacity(share_reveal)),
                    )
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
                            app.dispatch(
                                UiAction::Clicked {
                                    id: "now-album".into(),
                                },
                                cx,
                            );
                        }))
                    })
                    .child(
                        div()
                            .size(px(side))
                            .flex_shrink_0()
                            .rounded(px(PANEL_RADIUS))
                            // Placeholder fill only: a painted bg behind a loaded cover shows as a rim at the rounded edges.
                            .when(image.is_none(), |d| d.bg(rgb(BG_ELEVATED)))
                            .children(image.map(|image| {
                                img(image)
                                    .size_full()
                                    .rounded(px(PANEL_RADIUS))
                                    .object_fit(ObjectFit::Cover)
                            })),
                    ),
            )
            .children(switch_pill.map(|pill| pill.self_start()))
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

    // 2. The playing artist's other music videos, two to a row.
    if let Some(section) = related_videos(app, width - 32., cx) {
        sections = sections.child(div().px_4().child(section));
    }

    // 3. Full-bleed 3:2 "About the artist" photo card (exact `view.rs:3794-3824`)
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

    // Spotify card: 16 padding + 177 clipped content + 16 padding. Lines start under the
    // header and are cut by the box; no fixed line count, so the card never pads with blank space.
    let tinted = card_tint(card_bg, HOVER_ID, app);
    let transparent = Rgba { a: 0., ..tinted };
    let mut lines_col = div().flex().flex_col().gap_4();

    if !lines.is_empty() {
        let sung = app.bridge.state.active_line().unwrap_or(0);
        let start = sung.saturating_sub(1);
        for (idx, line) in lines.iter().enumerate().skip(start).take(8) {
            let dist = idx as i64 - sung as i64;
            let opacity = match dist {
                0 => 1.0,
                1 => 0.65,
                2.. => 0.40,
                _ => 0.48,
            };
            lines_col = lines_col.child(
                div()
                    .text_2xl()
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .opacity(opacity)
                    .child(if line.is_gap() {
                        div()
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .child(glyph("music", 15.0, TEXT_PRIMARY))
                            .into_any_element()
                    } else {
                        line.text.clone().into_any_element()
                    }),
            );
        }
    } else {
        for line in plain.iter().filter(|l| !l.trim().is_empty()).take(8) {
            lines_col = lines_col.child(
                div()
                    .text_2xl()
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(line.clone()),
            );
        }
    }

    let header = div()
        .h(px(25.))
        .flex()
        .items_center()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(TEXT_PRIMARY))
        .child(preview_label);

    // Mask emulation: fade the top 8px (57..65) and the bottom 48px (145..193) of the lines box.
    let card = div()
        .relative()
        .h(px(LYRICS_CARD_H))
        .p_4()
        .flex()
        .flex_col()
        .rounded(px(PANEL_RADIUS))
        .bg(tinted)
        .overflow_hidden()
        .child(header)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .mt_4()
                .overflow_hidden()
                .child(lines_col),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(57.))
                .h(px(8.))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(tinted, 0.0),
                    linear_color_stop(transparent, 1.0),
                )),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(16.))
                .h(px(48.))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(transparent, 0.0),
                    linear_color_stop(tinted, 1.0),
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
                        app.dispatch(
                            UiAction::Clicked {
                                id: "lyrics".into(),
                            },
                            cx,
                        );
                    }))
                    .child(show_more),
            )
        });

    Some(hover_card(card, HOVER_ID, cx))
}

fn about_artist_card(
    app: &mut SurcoApp,
    width: f32,
    cx: &mut Context<SurcoApp>,
) -> Option<Stateful<Div>> {
    const HOVER_ID: &str = "panel-about-artist";
    let card_bg = card_tint(rgb(BG_ELEVATED), HOVER_ID, app);
    let (artist, words) = app.bridge.state.about_artist()?.clone();
    let followed = app.bridge.state.is_followed(&artist);
    let art = app.cover(artist.artwork_url.as_deref());
    let photo_h = (width * 2.0 / 3.0).round();

    let quoted = words
        .as_deref()
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(|w| match w.char_indices().nth(ABOUT_WORDS) {
            Some((end, _)) => format!(
                "{}…",
                w[..end]
                    .rsplit_once(char::is_whitespace)
                    .map_or(&w[..end], |(kept, _)| kept)
            ),
            None => w.to_owned(),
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
                app.dispatch(
                    UiAction::Clicked {
                        id: "about-artist".into(),
                    },
                    cx,
                );
            }))
            .child(
                img(photo)
                    .size_full()
                    .rounded_t(px(PANEL_RADIUS))
                    .object_fit(ObjectFit::Cover),
            )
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
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: "about-artist".into(),
                                    },
                                    cx,
                                );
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
                    .children(
                        quoted.map(|q| div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(q)),
                    ),
            ),
    )
}

/// Spotify's "Related music videos": a heading, then two 16:9 clips side by side, each with its
/// title and artist under it. A click plays the artist's videos from that one on.
pub(super) fn related_videos(
    app: &mut SurcoApp,
    width: f32,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    let videos: Vec<surco_core::Track> = app
        .bridge
        .state
        .related_videos()
        .into_iter()
        .take(2)
        .cloned()
        .collect();
    if videos.is_empty() {
        return None;
    }
    let gap = 12.;
    let tile = ((width - gap) / 2.).max(80.);
    let thumb_h = (tile * 9. / 16.).round();
    let mut row = div().flex().gap(px(gap));
    for (index, video) in videos.iter().enumerate() {
        let id = format!("npv-video:{index}");
        let click = id.clone();
        let thumb = match app.cover(video.artwork_url.as_deref()) {
            Some(image) => img(image)
                .w(px(tile))
                .h(px(thumb_h))
                .rounded(px(encore::RADIUS_BASE))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .w(px(tile))
                .h(px(thumb_h))
                .rounded(px(encore::RADIUS_BASE))
                .bg(rgb(BG_ELEVATED))
                .into_any_element(),
        };
        row = row.child(
            div()
                .id(SharedString::from(id))
                .w(px(tile))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap_1()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: click.clone().into(),
                        },
                        cx,
                    );
                }))
                .child(div().pb_1().child(thumb))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(TEXT_PRIMARY))
                        .truncate()
                        .child(video.title.clone()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .truncate()
                        .child(video.artist.clone()),
                ),
        );
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(text("desktop-related-videos")),
            )
            .child(row),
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
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: "next-queue".into(),
                                    },
                                    cx,
                                );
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
                        app.dispatch(
                            UiAction::Clicked {
                                id: "upcoming:0".into(),
                            },
                            cx,
                        );
                    }))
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
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(next.title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_SECONDARY))
                                    .truncate()
                                    .child(next.artist),
                            ),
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
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .child(text("desktop-queue")),
        )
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

    div().size_full().flex().flex_col().child(header).child(
        div()
            .min_h_0()
            .flex_1()
            .overflow_y_scrollbar()
            .child(queue_body(app, cx)),
    )
}

pub(super) fn queue_body(app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    let phone = super::mobile_layout();
    let touch = super::mobile::TOUCH_TARGET;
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
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_SECONDARY))
                                    .truncate()
                                    .child(current.artist),
                            ),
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
            .when(!upcoming.is_empty(), |d| {
                d.child(button("queue-clear", text("common-clear"), cx))
            }),
    );

    if upcoming.is_empty() {
        body = body.child(
            div()
                .text_sm()
                .text_color(rgb(TEXT_MUTED))
                .child(text("desktop-queue-empty")),
        );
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
                            .when(phone, |d| d.min_h(px(touch)))
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: play_id.clone(),
                                    },
                                    cx,
                                );
                            }))
                            .child(cover(art, px(36.)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_sm().truncate().child(track.title.clone()))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_SECONDARY))
                                            .truncate()
                                            .child(track.artist.clone()),
                                    ),
                            ),
                    )
                    .child(icon_btn_at(
                        remove_id,
                        "close",
                        text("common-remove"),
                        Placement::Left,
                        13.,
                        if phone { touch } else { 24. },
                        false,
                        false,
                        cx,
                    )),
            );
        }
    }

    body
}

/// Listen-together activity, in Spotify's "Listening activity" layout: the room's people, what they
/// play, and its chat. The body unrolls from the top when the panel opens.
fn render_activity_panel(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let reduce_motion = app.bridge.state.settings.reduce_motion;
    let room = app.bridge.state.room.clone();
    let header = div()
        .h(px(64.))
        .pl_4()
        .pr_2()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .child(text("common-together")),
        )
        // Shut from its own header, as the queue is: the same as the bar's toggle, but
        // not the bar's element id, which this button would share.
        .child(icon_btn_at(
            "toggle-panel",
            "close",
            text("desktop-hide-panel"),
            Placement::Bottom,
            16.,
            32.,
            false,
            false,
            cx,
        ));

    let mut body = div().flex().flex_col();
    match room {
        None => {
            let code = app.bridge.state.room_code.clone();
            let code_input = room_input(app, "room-code", &code, "common-code", window, cx);
            // Centred and quiet, as Spotify's own: people listening together, what it is, the
            // way to start a room, and below a rule, the way into one.
            let face = |ink: u32, size: f32, icon: Option<&'static str>| {
                div()
                    .size(px(size))
                    .flex_shrink_0()
                    .rounded_full()
                    .border(px(3.))
                    .border_color(rgb(0x121212))
                    .bg(rgb(ink))
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(icon.map(|icon| glyph(icon, size * 0.42, 0x000000)))
            };
            let faces = div()
                .flex()
                .items_center()
                .child(face(0xF99498, 48., None))
                .child(div().ml(px(-14.)).child(face(0xA9A0FF, 72., Some("together"))))
                .child(div().ml(px(-14.)).child(face(0xC9F56C, 48., None)));
            let rule = div()
                .w_full()
                .mt_8()
                .flex()
                .items_center()
                .gap_3()
                .child(div().flex_1().h(px(1.)).bg(rgba(0xFFFFFF1F)))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(text("common-together-or-join")),
                )
                .child(div().flex_1().h(px(1.)).bg(rgba(0xFFFFFF1F)));
            body = body.child(
                div()
                    .px_6()
                    .pt_8()
                    .pb_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(faces)
                    .child(
                        div()
                            .mt_5()
                            .max_w(px(280.))
                            .text_center()
                            .text_sm()
                            .line_height(px(20.))
                            .text_color(rgb(TEXT_SECONDARY))
                            .child(text("common-together-detail")),
                    )
                    .child(
                        div().w_full().mt_6().child(
                            pill("activity-host", "room-host", text("common-together-host-go"), true, true, cx)
                                .w_full()
                            .h(px(44.)),
                        ),
                    )
                    .child(rule)
                    .child(
                        div()
                            .w_full()
                            .mt_4()
                            .h(px(44.))
                            .px_4()
                            .rounded_full()
                            .bg(rgba(0xFFFFFF14))
                            .border_1()
                            .border_color(rgba(0xFFFFFF14))
                            .flex()
                            .items_center()
                            .child(code_input),
                    )
                    .child(
                        div().w_full().mt_3().child(
                            pill(
                                "activity-join",
                                "room-join",
                                text("common-together-join-go"),
                                false,
                                !code.is_empty(),
                                cx,
                            )
                            .w_full()
                            .h(px(44.)),
                        ),
                    )
                    .when_some(app.bridge.state.room_error.clone(), |d, error| {
                        d.child(
                            div()
                                .mt_3()
                                .text_center()
                                .text_sm()
                                .text_color(rgb(encore::TEXT_NEGATIVE))
                                .child(error),
                        )
                    }),
            );
        }
        Some(room) => {
            let status = match room.phase {
                Phase::Connecting => text("common-together-connecting").to_owned(),
                Phase::Waiting => text("common-together-waiting").to_owned(),
                Phase::Live if room.hosting => {
                    localized!("common-together-hosting", relays = room.relays)
                }
                Phase::Live => localized!("common-together-live", relays = room.relays),
                Phase::LostHost => text("common-together-lost").to_owned(),
                Phase::Ended => text("common-together-ended").to_owned(),
            };
            body = body.child(
                div()
                    .px_4()
                    .pt_2()
                    .pb_2()
                    .text_sm()
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(status),
            );
            let playing = app
                .bridge
                .state
                .current()
                .map(|track| format!("{} • {}", track.title, track.artist))
                .unwrap_or_default();
            for member in &room.members {
                let initial = member
                    .name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_default();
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
                                            d.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_sm()
                                                    .text_color(rgb(TEXT_SECONDARY))
                                                    .child(text("common-together-host-tag")),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(TEXT_SECONDARY))
                                        .truncate()
                                        .child(playing.clone()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(glyph("music", 16., TEXT_SECONDARY))
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(rgb(TEXT_SECONDARY))
                                                .child(room.code.clone()),
                                        ),
                                ),
                        ),
                );
            }

            let chat = app.bridge.state.room_chat.clone();
            let mut lines = div()
                .id("activity-chat-lines")
                .max_h(px(160.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_1();
            if room.chat.is_empty() {
                lines = lines.child(
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(text("common-together-chat-empty")),
                );
            }
            for line in room.chat {
                let name: &str = if line.mine {
                    text("common-together-you")
                } else {
                    &line.name
                };
                lines = lines.child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(
                    match line.said {
                        Said::Joined => localized!("common-together-joined", name = name),
                        Said::Suggested => {
                            localized!("common-together-suggested", name = name, title = line.text)
                        }
                        Said::Chat | Said::Reacted => format!("{name}: {}", line.text),
                    },
                ));
            }
            let chat_input = room_input(
                app,
                "room-chat",
                &chat,
                "common-together-chat-placeholder",
                window,
                cx,
            );
            body = body
                .child(
                    div()
                        .px_4()
                        .pt_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .child(text("common-together-chat")),
                        )
                        .child(lines)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .h(px(40.))
                                        .px_3()
                                        .rounded(px(4.))
                                        .bg(rgba(0xFFFFFF1A))
                                        .flex()
                                        .items_center()
                                        .child(chat_input),
                                )
                                .child(pill(
                                    "activity-send",
                                    "room-send",
                                    text("common-together-send"),
                                    true,
                                    !chat.trim().is_empty(),
                                    cx,
                                )),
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
                        .child(icon_btn_at(
                            "room-invite",
                            "share-2",
                            text("common-together-invite"),
                            Placement::Bottom,
                            16.,
                            32.,
                            false,
                            false,
                            cx,
                        ))
                        .child(pill(
                            "activity-copy",
                            "room-copy",
                            text("common-together-copy"),
                            false,
                            true,
                            cx,
                        ))
                        .child(pill(
                            "activity-leave",
                            "room-leave",
                            text("common-together-leave"),
                            false,
                            true,
                            cx,
                        )),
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
                Animation::new(Duration::from_millis(400))
                    .with_easing(gpui_kit::base::animation::cubic_bezier(0.4, 0., 0.6, 1.)),
                move |el, t| el.opacity(t).when(t < 1., |el| el.max_h(px(t * reveal_h))),
            )
            .into_any_element()
    };

    div().size_full().flex().flex_col().child(header).child(
        div()
            .min_h_0()
            .flex_1()
            .overflow_y_scrollbar()
            .child(reveal),
    )
}

/// A Spotify pill: white with black text for the lead action, outlined for the rest. Its element
/// id is its own, so the same action can sit in two places at once.
fn pill(
    elem: &'static str,
    action: &'static str,
    label: &'static str,
    lead: bool,
    enabled: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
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
        pill.border_1()
            .border_color(rgb(0x7C7C7C))
            .text_color(rgb(0xFFFFFF))
    };
    if !enabled {
        return pill.opacity(0.4);
    }
    pill.cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: action.to_owned(),
                },
                cx,
            );
        }))
}

/// A room's code or chat field, on the translucent well the Spotify inputs sit in.
fn room_input(
    app: &mut SurcoApp,
    id: &str,
    value: &str,
    placeholder: &str,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Input {
    let entity = app.text_input(id, value, text(placeholder), window, cx);
    if app.bridge.state.focus.as_deref() == Some(id) {
        app.bridge.state.focus.take();
        entity.focus_handle(cx).focus(window, cx);
    }
    Input::new(&entity).appearance(false)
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
