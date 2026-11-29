//! Authentic Spotify-style sweeping shimmer skeletons extracted via REA
//! (`web-player.3c8775f0.css`, `@keyframes JHMAhdPuzplCMmYd5w6p`:
//! `linear-gradient(90deg, #0000, #ffffff1a, #0000)`, 2s infinite left-to-right sweep).

use std::time::Duration;

use gpui_kit::{prelude::*, *};

use crate::theme::{encore, BG_ELEVATED, BG_SURFACE, CONTROL_RADIUS, PANEL_RADIUS};

const SHIMMER_DURATION: Duration = Duration::from_millis(1800);
const SHIMMER_BASE: u32 = 0x242424;

/// Horizontal sweeping shimmer placeholder matching Spotify's `:after` shimmer wave.
pub(crate) fn shimmer_box(
    id: impl Into<SharedString>,
    width: Length,
    height: Pixels,
    radius: f32,
) -> Div {
    let id = id.into();
    div()
        .relative()
        .w(width)
        .h(height)
        .flex_shrink_0()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(rgb(SHIMMER_BASE))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w_full()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgba(0xFFFFFF00), 0.0),
                    linear_color_stop(rgba(0xFFFFFF1E), 0.5),
                ))
                .with_animation(
                    id,
                    Animation::new(SHIMMER_DURATION).repeat(),
                    |el, delta| el.left(relative(-1.0 + 2.0 * delta)),
                ),
        )
}

pub(crate) fn shimmer_circle(id: impl Into<SharedString>, size: f32) -> Div {
    let id = id.into();
    div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(SHIMMER_BASE))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w_full()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgba(0xFFFFFF00), 0.0),
                    linear_color_stop(rgba(0xFFFFFF1E), 0.5),
                ))
                .with_animation(
                    id,
                    Animation::new(SHIMMER_DURATION).repeat(),
                    |el, delta| el.left(relative(-1.0 + 2.0 * delta)),
                ),
        )
}

/// Cover artwork shimmer placeholder used while an image or video frame is still loading.
pub(crate) fn shimmer_cover(id: impl Into<SharedString>, size: Pixels, round: bool) -> Div {
    if round {
        shimmer_circle(id, f32::from(size))
    } else {
        shimmer_box(id, size.into(), size, CONTROL_RADIUS)
    }
}

/// Horizontal card shelf skeleton (used on Home while recommendations load).
pub(crate) fn home_shelf_skeleton(prefix: &'static str, count: usize, round: bool) -> Div {
    let mut cards = div().flex().flex_nowrap().overflow_hidden().gap_3();
    for i in 0..count {
        let art = if round {
            shimmer_circle(format!("skel:{prefix}:art:{i}"), 156.)
        } else {
            shimmer_box(
                format!("skel:{prefix}:art:{i}"),
                px(156.).into(),
                px(156.),
                encore::RADIUS_LG,
            )
        };
        cards = cards.child(
            div()
                .w(px(176.))
                .flex_shrink_0()
                .p_2p5()
                .rounded(px(encore::RADIUS_LG))
                .flex()
                .flex_col()
                .gap_2()
                .child(art)
                .child(shimmer_box(format!("skel:{prefix}:t:{i}"), px(124.).into(), px(14.), 4.))
                .child(shimmer_box(format!("skel:{prefix}:s:{i}"), px(92.).into(), px(11.), 4.)),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(shimmer_box(format!("skel:{prefix}:hdr"), px(180.).into(), px(20.), 4.))
        .child(cards)
}

/// Full Spotify Hero + Action Bar + Tracklist shimmer skeleton for `Page::Loading`.
pub(crate) fn detail_page_skeleton(round_art: bool) -> Div {
    let art = if round_art {
        shimmer_circle("skel:hero:art", 192.)
    } else {
        shimmer_box("skel:hero:art", px(192.).into(), px(192.), encore::RADIUS_BASE)
    };

    let hero = div()
        .w_full()
        .px_6()
        .pt_8()
        .pb_6()
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgba(0x2A2A2ACC), 0.0),
            linear_color_stop(rgb(BG_SURFACE), 1.0),
        ))
        .flex()
        .items_end()
        .gap_6()
        .child(art)
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_3()
                .child(shimmer_box("skel:hero:eyebrow", px(72.).into(), px(12.), 4.))
                .child(shimmer_box("skel:hero:title", px(320.).into(), px(42.), 6.))
                .child(shimmer_box("skel:hero:meta", px(190.).into(), px(14.), 4.)),
        );

    let action_bar = div()
        .px_6()
        .py_4()
        .flex()
        .items_center()
        .gap_4()
        .child(shimmer_circle("skel:hero:play", encore::CONTROL_LG))
        .child(shimmer_circle("skel:hero:a1", 32.))
        .child(shimmer_circle("skel:hero:a2", 32.));

    let mut rows = div().px_6().pb_6().flex().flex_col().gap_1();
    for i in 0..8 {
        let title_w = 150. + ((i * 37) % 130) as f32;
        rows = rows.child(
            div()
                .h(px(encore::ROW_HEIGHT))
                .px_4()
                .flex()
                .items_center()
                .gap_4()
                .child(shimmer_box(format!("skel:row:idx:{i}"), px(18.).into(), px(12.), 3.))
                .child(shimmer_box(format!("skel:row:art:{i}"), px(40.).into(), px(40.), CONTROL_RADIUS))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(shimmer_box(format!("skel:row:t:{i}"), px(title_w).into(), px(13.), 4.))
                        .child(shimmer_box(format!("skel:row:a:{i}"), px(110.).into(), px(11.), 4.)),
                )
                .child(shimmer_box(format!("skel:row:d:{i}"), px(38.).into(), px(12.), 4.)),
        );
    }

    div().flex().flex_col().child(hero).child(action_bar).child(rows)
}

/// Live search loading shimmer skeleton: Top Result card + tracklist rows + artist row.
pub(crate) fn search_results_skeleton() -> Div {
    let top_card = div()
        .p_4()
        .rounded(px(PANEL_RADIUS))
        .bg(rgb(BG_ELEVATED))
        .flex()
        .items_center()
        .gap_4()
        .child(shimmer_box("skel:sr:top-art", px(88.).into(), px(88.), CONTROL_RADIUS))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .child(shimmer_box("skel:sr:top-tag", px(90.).into(), px(11.), 4.))
                .child(shimmer_box("skel:sr:top-title", px(220.).into(), px(22.), 4.))
                .child(shimmer_box("skel:sr:top-sub", px(140.).into(), px(13.), 4.)),
        );

    let mut rows = div().flex().flex_col().gap_1();
    for i in 0..5 {
        let w = 140. + ((i * 43) % 120) as f32;
        rows = rows.child(
            div()
                .h(px(encore::ROW_HEIGHT))
                .px_4()
                .flex()
                .items_center()
                .gap_4()
                .child(shimmer_box(format!("skel:sr:art:{i}"), px(40.).into(), px(40.), CONTROL_RADIUS))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(shimmer_box(format!("skel:sr:t:{i}"), px(w).into(), px(13.), 4.))
                        .child(shimmer_box(format!("skel:sr:a:{i}"), px(100.).into(), px(11.), 4.)),
                )
                .child(shimmer_box(format!("skel:sr:d:{i}"), px(36.).into(), px(12.), 4.)),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(top_card)
        .child(rows)
        .child(home_shelf_skeleton("sr-artists", 5, true))
}

/// Synced lyrics loading shimmer skeleton: staggered sweeping lyric bars.
pub(crate) fn lyrics_skeleton() -> Div {
    let widths = [280., 340., 220., 380., 260., 310., 190., 350.];
    let mut lines = div().flex().flex_col().gap_4().px_4().py_4();
    for (i, w) in widths.into_iter().enumerate() {
        lines = lines.child(shimmer_box(format!("skel:lyr:{i}"), px(w).into(), px(22.), 6.));
    }
    lines
}
