//! Loading placeholders. The sweep follows the REA-captured Web Player CSS:
//! a transparent–10% white–transparent wave moving from -100% to +100%.

use std::{sync::Arc, time::Duration};

use gpui_kit::{prelude::*, *};
use surco_engine::backend::Target;

use crate::host::SurcoApp;
use crate::icons::glyph;
use crate::theme::{encore, BG_ELEVATED, BG_SURFACE, CONTROL_RADIUS, PANEL_RADIUS};

const SHIMMER_DURATION: Duration = Duration::from_secs(2);
const SHIMMER_BASE: u32 = 0xFFFFFF1A;

// The Web Player uses the default CSS timing function (`ease`).
fn sweep_ease(time: f32) -> f32 {
    if time <= 0. || time >= 1. {
        return time;
    }
    let cubic = |t: f32, a, b| {
        let u = 1. - t;
        3. * u * u * t * a + 3. * u * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..14 {
        let t = (low + high) * 0.5;
        if cubic(t, 0.25, 0.25) < time {
            low = t;
        } else {
            high = t;
        }
    }
    cubic((low + high) * 0.5, 0.1, 1.)
}

/// Paint both halves against the same rounded shape. A parent's rectangular
/// overflow mask alone does not clip a moving child to its rounded corners.
fn paint_sweep(bounds: Bounds<Pixels>, radius: Pixels, phase: f32, window: &mut Window) {
    let origin = 2. * phase - 1.;
    let scale = window.scale_factor();
    // Both masks must meet between device pixels. A fractional seam can cover
    // a sample twice and blend the two peaks into a bright vertical stripe.
    let seam = ((bounds.origin.x + bounds.size.width * (origin + 0.5)) * scale).round() / scale;
    for (start, end, rise) in [
        (origin, origin + 0.5, true),
        (origin + 0.5, origin + 1., false),
    ] {
        let from = start.max(0.);
        let to = end.min(1.);
        if from >= to {
            continue;
        }
        let alpha = |x: f32| {
            let t = (x - start) / (end - start);
            let a = if rise { t } else { 1. - t };
            rgba(0xFFFFFF00 | (a.clamp(0., 1.) * 26.).round() as u32)
        };
        let segment_left = bounds.origin.x + bounds.size.width * from;
        let segment_right = bounds.origin.x + bounds.size.width * to;
        let (left, right) = if rise {
            (segment_left, seam.min(bounds.right()))
        } else {
            (seam.max(bounds.left()), segment_right)
        };
        if left >= right {
            continue;
        }
        let clip = Bounds::new(
            point(left, bounds.origin.y),
            size(right - left, bounds.size.height),
        );
        let background = linear_gradient(
            90.,
            linear_color_stop(alpha(from), from),
            linear_color_stop(alpha(to), to),
        );
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            window.paint_quad(PaintQuad {
                corner_radii: Corners::all(radius),
                ..fill(bounds, background)
            });
        });
    }
}

pub(crate) fn shimmer_box(
    id: impl Into<SharedString>,
    width: Length,
    height: Pixels,
    radius: f32,
    motion: bool,
) -> Div {
    shimmer_shape(id, width, height, radius, rgba(SHIMMER_BASE), motion)
}

fn shimmer_shape(
    id: impl Into<SharedString>,
    width: Length,
    height: Pixels,
    radius: f32,
    base: Rgba,
    motion: bool,
) -> Div {
    let id = id.into();
    let radius = px(radius);
    div()
        .relative()
        .w(width)
        .h(height)
        .flex_shrink_0()
        .rounded(radius)
        .bg(base)
        .when(motion, |shape| {
            shape.child(
                div().absolute().inset_0().with_animation(
                    id,
                    Animation::new(SHIMMER_DURATION)
                        .repeat()
                        .with_easing(sweep_ease),
                    move |el, phase| {
                        el.child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, (), window, _| {
                                    paint_sweep(bounds, radius, phase, window)
                                },
                            )
                            .size_full(),
                        )
                    },
                ),
            )
        })
}

pub(crate) fn shimmer_circle(id: impl Into<SharedString>, size: f32, motion: bool) -> Div {
    shimmer_box(id, px(size).into(), px(size), size * 0.5, motion)
}

/// Keeps the same frame while fetching, decoding, or displaying artwork.
pub(crate) fn artwork(
    id: impl Into<SharedString>,
    image: Option<Arc<Image>>,
    pending: bool,
    size: f32,
    radius: f32,
    motion: bool,
) -> Div {
    let id = id.into();
    let side = px(size);
    let fallback = move || {
        let icon = if radius >= size * 0.5 {
            "profile"
        } else {
            "music"
        };
        div()
            .size(side)
            .flex()
            .items_center()
            .justify_center()
            .child(glyph(
                icon,
                (size * 0.42).min(40.),
                crate::theme::TEXT_SECONDARY,
            ))
            .into_any_element()
    };
    let content = if let Some(image) = image {
        img(image)
            .id(id)
            .size(side)
            .rounded(px(radius))
            .object_fit(ObjectFit::Cover)
            .with_loading(move || {
                shimmer_box("decode", side.into(), side, radius, motion).into_any_element()
            })
            .with_fallback(fallback)
            .into_any_element()
    } else if pending {
        shimmer_box(id, side.into(), side, radius, motion).into_any_element()
    } else {
        fallback()
    };
    div()
        .size(side)
        .flex_shrink_0()
        .rounded(px(radius))
        .bg(rgb(BG_ELEVATED))
        .overflow_hidden()
        .child(content)
}

/// Cover artwork placeholder used while an image is loading.
pub(crate) fn shimmer_cover(
    id: impl Into<SharedString>,
    size: Pixels,
    round: bool,
    motion: bool,
) -> Div {
    let radius = if round {
        f32::from(size) * 0.5
    } else {
        encore::RADIUS_LG
    };
    shimmer_box(id, size.into(), size, radius, motion)
}

/// Horizontal card shelf skeleton (used on Home while recommendations load).
pub(crate) fn home_shelf_skeleton(
    prefix: &'static str,
    count: usize,
    round: bool,
    motion: bool,
) -> Div {
    // The captured web shelf uses an 8px card, 16px inset, 12px shelf gap,
    // one square art block and two pill-shaped text lines. Keep circular art
    // for Surco's artist shelf to match the portraits that replace it.
    let mut cards = div()
        .min_w_0()
        .flex()
        .flex_nowrap()
        .overflow_hidden()
        .gap_2();
    for i in 0..count {
        let art = shimmer_shape(
            format!("skel:{prefix}:art:{i}"),
            px(156.).into(),
            px(156.),
            if round { 78. } else { encore::RADIUS_LG },
            rgb(0x333333),
            motion,
        );
        cards = cards.child(
            div()
                .w(px(176.))
                .flex_shrink_0()
                .p_2p5()
                .flex()
                .flex_col()
                .gap_2()
                .child(art)
                .child(shimmer_box(
                    format!("skel:{prefix}:t:{i}"),
                    px(114.).into(),
                    px(16.),
                    6.,
                    motion,
                ))
                .child(shimmer_box(
                    format!("skel:{prefix}:s:{i}"),
                    px(72.).into(),
                    px(14.),
                    5.,
                    motion,
                )),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            shimmer_box(
                format!("skel:{prefix}:hdr"),
                relative(0.55).into(),
                px(24.),
                6.,
                motion,
            )
            .max_w(px(262.)),
        )
        .child(cards)
}

/// Match the stacked mobile detail pages while the catalog loads.
pub(super) fn mobile_detail_skeleton(
    target: &Target,
    width: f32,
    motion: bool,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let top = crate::safe_area().0;
    let artist = matches!(target, Target::Artist(_) | Target::ArtistNamed(_));
    let song = matches!(target, Target::Song(_));
    let labels = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_3()
        .child(shimmer_box(
            "mobile-load-title",
            relative(0.55).into(),
            px(if artist { 35. } else { 28. }),
            6.,
            motion,
        ))
        .child(shimmer_box(
            "mobile-load-meta",
            relative(0.34).into(),
            px(12.),
            4.,
            motion,
        ));
    let hero = if artist {
        div()
            .relative()
            .h(px(264. + top))
            .flex_shrink_0()
            .child(shimmer_shape(
                "mobile-load-artist",
                relative(1.).into(),
                px(264. + top),
                0.,
                rgb(0x27272A),
                motion,
            ))
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x12121200), 0.25),
                linear_color_stop(rgb(BG_SURFACE), 1.),
            )))
            .child(div().absolute().left_4().right_4().bottom_4().child(labels))
    } else {
        let art = super::mobile::detail_art_size(width);
        div()
            .w_full()
            .px_4()
            .pt(px(top + super::mobile::TOUCH_TARGET))
            .pb_4()
            .bg(linear_gradient(
                180.,
                linear_color_stop(rgb(0x27272A), 0.),
                linear_color_stop(rgb(BG_SURFACE), 1.),
            ))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_4()
            .child(shimmer_cover("mobile-load-cover", px(art), false, motion).mx_auto())
            .child(labels)
    };
    div()
        .size_full()
        .relative()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(hero)
        .child(
            div()
                .px_4()
                .py_2()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_5()
                        .child(shimmer_circle("mobile-load-action", 24., motion))
                        .child(shimmer_circle("mobile-load-more-action", 24., motion)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_5()
                        .child(shimmer_circle("mobile-load-shuffle", 24., motion))
                        .child(shimmer_circle("mobile-load-play", 56., motion)),
                ),
        )
        .when(!song, |d| {
            d.child(
                div()
                    .px_4()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .when(artist, |d| {
                        d.child(
                            shimmer_box("mobile-load-section", px(90.).into(), px(22.), 5., motion)
                                .mb_2(),
                        )
                    })
                    .children((0..7).map(|index| {
                        div()
                            .w_full()
                            .h(px(60.))
                            .flex()
                            .items_center()
                            .gap_3()
                            .when(artist, |d| {
                                d.child(shimmer_cover(
                                    format!("mobile-load-art:{index}"),
                                    px(44.),
                                    false,
                                    motion,
                                ))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(shimmer_box(
                                        format!("mobile-load-track:{index}"),
                                        relative(0.74 - (index % 3) as f32 * 0.12).into(),
                                        px(13.),
                                        4.,
                                        motion,
                                    ))
                                    .child(shimmer_box(
                                        format!("mobile-load-artist:{index}"),
                                        relative(0.38).into(),
                                        px(10.),
                                        4.,
                                        motion,
                                    )),
                            )
                            .child(
                                shimmer_box(
                                    format!("mobile-load-more:{index}"),
                                    px(20.).into(),
                                    px(4.),
                                    2.,
                                    motion,
                                )
                                .mx_3(),
                            )
                    })),
            )
        })
        .child(super::mobile::detail_back(cx))
}

/// Full Spotify Hero + Action Bar + Tracklist shimmer skeleton for `Page::Loading`.
pub(crate) fn detail_page_skeleton(target: &Target, width: f32, motion: bool) -> Div {
    let artist = matches!(target, Target::Artist(_) | Target::ArtistNamed(_));
    let song = matches!(target, Target::Song(_));
    let compact = width < 540.;
    let artwork_side = px(if compact { 128. } else { 192. });
    let inset = px(if compact { 16. } else { 24. });

    let labels = div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_3()
        .child(shimmer_box(
            "skel:hero:eyebrow",
            px(72.).into(),
            px(12.),
            4.,
            motion,
        ))
        .child(
            shimmer_box(
                "skel:hero:title",
                relative(0.8).into(),
                px(if artist { 68. } else { 42. }),
                6.,
                motion,
            )
            .max_w(px(320.)),
        )
        .child(
            shimmer_box("skel:hero:meta", relative(0.65).into(), px(14.), 4., motion)
                .max_w(px(190.)),
        );
    let hero = if artist {
        div()
            .relative()
            .w_full()
            .h(px(344.))
            .flex_shrink_0()
            .child(shimmer_shape(
                "skel:hero:banner",
                relative(1.).into(),
                px(344.),
                8.,
                rgb(0x29292B),
                motion,
            ))
            .child(div().absolute().left_6().right_6().bottom_6().child(labels))
    } else {
        div()
            .w_full()
            .px(inset)
            .pt(px(if compact { 24. } else { 32. }))
            .pb(inset)
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgba(0x2A2A2ACC), 0.0),
                linear_color_stop(rgb(BG_SURFACE), 1.0),
            ))
            .flex()
            .items_end()
            .gap(inset)
            .child(shimmer_box(
                "skel:hero:art",
                artwork_side.into(),
                artwork_side,
                encore::RADIUS_BASE,
                motion,
            ))
            .child(labels.flex_1())
    };

    let action_bar = div()
        .px_6()
        .py_4()
        .flex()
        .items_center()
        .gap_4()
        .child(shimmer_circle("skel:hero:play", encore::CONTROL_LG, motion))
        .child(shimmer_circle("skel:hero:a1", 32., motion))
        .child(shimmer_circle("skel:hero:a2", 32., motion));

    let mut rows = div().px(inset).pb_6().flex().flex_col();
    for i in 0..8 {
        rows = rows.child(
            div()
                .h(px(encore::ROW_HEIGHT))
                .px_4()
                .flex()
                .items_center()
                .gap_4()
                .child(shimmer_box(
                    format!("skel:row:idx:{i}"),
                    px(18.).into(),
                    px(12.),
                    3.,
                    motion,
                ))
                .when(!matches!(target, Target::Album(_)), |d| {
                    d.child(shimmer_box(
                        format!("skel:row:art:{i}"),
                        px(40.).into(),
                        px(40.),
                        CONTROL_RADIUS,
                        motion,
                    ))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            shimmer_box(
                                format!("skel:row:t:{i}"),
                                relative(0.68 - (i % 3) as f32 * 0.1).into(),
                                px(13.),
                                4.,
                                motion,
                            )
                            .max_w(px(280.)),
                        )
                        .child(
                            shimmer_box(
                                format!("skel:row:a:{i}"),
                                relative(0.42).into(),
                                px(11.),
                                4.,
                                motion,
                            )
                            .max_w(px(110.)),
                        ),
                )
                .child(shimmer_box(
                    format!("skel:row:d:{i}"),
                    px(38.).into(),
                    px(12.),
                    4.,
                    motion,
                )),
        );
    }

    div()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(hero)
        .child(action_bar)
        .when(!song, |d| d.child(rows))
}

pub(crate) fn search_top_skeleton(motion: bool) -> Div {
    div()
        .min_h(px(224.))
        .p_5()
        .rounded(px(PANEL_RADIUS))
        .bg(rgb(BG_ELEVATED))
        .flex()
        .flex_col()
        .justify_between()
        .gap_4()
        .child(shimmer_box(
            "skel:sr:top-art",
            px(92.).into(),
            px(92.),
            CONTROL_RADIUS,
            motion,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(shimmer_box(
                    "skel:sr:top-title",
                    relative(0.78).into(),
                    px(34.),
                    4.,
                    motion,
                ))
                .child(shimmer_box(
                    "skel:sr:top-sub",
                    relative(0.4).into(),
                    px(16.),
                    4.,
                    motion,
                )),
        )
}

pub(crate) fn search_track_skeleton(count: usize, motion: bool) -> Div {
    let phone = super::mobile_layout();
    let mut rows = div().flex().flex_col().min_w_0();
    for i in 0..count {
        let side = px(if phone { 44. } else { 40. });
        rows = rows.child(
            div()
                .h(px(if phone { 60. } else { encore::ROW_HEIGHT }))
                .when(!phone, |d| d.px_4())
                .flex()
                .items_center()
                .gap_4()
                .child(shimmer_box(
                    format!("skel:sr:art:{i}"),
                    side.into(),
                    side,
                    CONTROL_RADIUS,
                    motion,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(shimmer_box(
                            format!("skel:sr:t:{i}"),
                            relative(0.68 - (i % 3) as f32 * 0.1).into(),
                            px(13.),
                            4.,
                            motion,
                        ))
                        .child(shimmer_box(
                            format!("skel:sr:a:{i}"),
                            relative(0.38).into(),
                            px(11.),
                            4.,
                            motion,
                        )),
                )
                .child(shimmer_box(
                    format!("skel:sr:d:{i}"),
                    px(if phone { 20. } else { 36. }).into(),
                    px(if phone { 4. } else { 12. }),
                    4.,
                    motion,
                )),
        );
    }

    rows
}

/// Synced lyrics loading shimmer skeleton: staggered sweeping lyric bars.
pub(crate) fn lyrics_skeleton(motion: bool) -> Div {
    if super::mobile_layout() {
        return div().w_full().flex().flex_col().gap_5().children(
            [0.84, 0.64, 0.92, 0.57, 0.78, 0.71]
                .into_iter()
                .enumerate()
                .map(|(index, width)| {
                    shimmer_box(
                        format!("mobile-load-lyric:{index}"),
                        relative(width).into(),
                        px(24.),
                        6.,
                        motion,
                    )
                }),
        );
    }
    let widths = [280., 340., 220., 380., 260., 310., 190., 350.];
    let mut lines = div().flex().flex_col().gap_4().px_4().py_4();
    for (i, w) in widths.into_iter().enumerate() {
        lines = lines.child(shimmer_box(
            format!("skel:lyr:{i}"),
            px(w).into(),
            px(22.),
            6.,
            motion,
        ));
    }
    lines
}
