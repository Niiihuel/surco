use gpui_kit::{component::Selectable, prelude::*, *};
use surco_engine::state::large_cover;
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::theme::{
    ACCENT, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, PANEL_RADIUS, TEXT_MUTED, TEXT_SECONDARY,
};

use super::{button, cover, pane, text};

pub(super) fn render(
    app: &mut SurcoApp,
    width: f32,
    _window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    if !app.bridge.state.panel_open {
        return None;
    }
    let panel_width = app.bridge.state.right_width.min(width * 0.30).max(240.);
    let queue_open = app.bridge.state.queue_open;

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(button("now-playing-view", text("desktop-now-playing"), cx).selected(!queue_open))
                .child(button("queue", text("desktop-queue"), cx).selected(queue_open)),
        )
        .child(button("toggle-panel-open", "×", cx));

    let body = div()
        .id("right-panel")
        .min_h_0()
        .flex_1()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_3();

    if queue_open {
        return Some(
            pane()
                .w(px(panel_width))
                .flex_shrink_0()
                .p_3()
                .gap_3()
                .child(header)
                .child(render_queue(app, body, cx)),
        );
    }

    let Some(track) = app.bridge.state.current().cloned() else {
        return Some(
            pane()
                .w(px(panel_width))
                .flex_shrink_0()
                .p_3()
                .gap_3()
                .child(header)
                .child(body.child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(text("desktop-nothing-playing")))),
        );
    };

    let format = app.bridge.state.format_of(&track.id).map(str::to_owned);
    let liked = app.bridge.state.is_liked(&track.id);
    let clips_on = app.bridge.state.settings.clips;
    let has_clip = app
        .bridge
        .state
        .clip
        .as_ref()
        .is_some_and(|(id, f)| *id == track.id && f.is_some());
    let video_frame = app.video.frame();
    let large = track.artwork_url.as_deref().map(large_cover);
    let image = app
        .cover(large.as_deref())
        .or_else(|| app.cover(track.artwork_url.as_deref()));
    let about = app.bridge.state.about_artist().cloned();
    let next_track = app.bridge.state.player.upcoming.first().cloned();
    let art_side = (panel_width - 24.).clamp(180., 280.);

    let media_box = if let Some(frame) = video_frame {
        div()
            .size(px(art_side))
            .rounded(px(PANEL_RADIUS))
            .overflow_hidden()
            .bg(rgb(BG_ELEVATED))
            .child(img(frame).size_full().object_fit(ObjectFit::Cover))
    } else {
        cover(image, px(art_side))
    };

    let mut content = body
        .child(media_box)
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().font_weight(FontWeight::BOLD).truncate().child(track.title.clone()))
                        .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).truncate().child(track.artist.clone()))
                        .children(track.album.clone().map(|a| {
                            div().text_xs().text_color(rgb(TEXT_MUTED)).truncate().child(a)
                        })),
                )
                .child(button("like", if liked { "♥" } else { "♡" }, cx)),
        )
        .children(format.map(|fmt| {
            div()
                .text_xs()
                .text_color(rgb(TEXT_MUTED))
                .px_2()
                .py_0p5()
                .rounded(px(CONTROL_RADIUS))
                .bg(rgb(BG_ELEVATED))
                .child(fmt)
        }))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(button("lyrics", text("desktop-lyrics"), cx))
                .child(button("cinema", "Cinema", cx))
                .when(has_clip, |d| {
                    d.child(button("cover-clips", if clips_on { "Video ●" } else { "Video" }, cx).selected(clips_on))
                })
                .child(button("now-share", "Share", cx)),
        );

    if let Some((artist, bio)) = about {
        let artist_art = app.cover(artist.artwork_url.as_deref());
        let followed = app.bridge.state.is_followed(&artist);
        content = content.child(
            div()
                .p_3()
                .rounded(px(PANEL_RADIUS))
                .bg(rgb(BG_ELEVATED))
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child("About the artist"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(div().rounded_full().overflow_hidden().child(cover(artist_art, px(40.))))
                                .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(artist.name)),
                        )
                        .child(button("about-follow", if followed { "Following" } else { "Follow" }, cx)),
                )
                .children(bio.map(|text| div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(text))),
        );
    }

    if let Some(next) = next_track {
        let next_art = app.cover(next.artwork_url.as_deref());
        content = content.child(
            div()
                .p_3()
                .rounded(px(PANEL_RADIUS))
                .bg(rgb(BG_ELEVATED))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child("Next in queue"))
                        .child(button("next-queue", "Open queue", cx)),
                )
                .child(
                    div()
                        .id("next-up-preview")
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.dispatch(UiAction::Clicked { id: "upcoming:0".into() }, cx);
                        }))
                        .child(cover(next_art, px(36.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().truncate().child(next.title))
                                .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).truncate().child(next.artist)),
                        ),
                ),
        );
    }

    Some(
        pane()
            .w(px(panel_width))
            .flex_shrink_0()
            .p_3()
            .gap_3()
            .child(header)
            .child(content),
    )
}

fn render_queue(app: &mut SurcoApp, mut body: Stateful<Div>, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    if let Some(current) = app.bridge.state.current().cloned() {
        let art = app.cover(current.artwork_url.as_deref());
        body = body
            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(text("desktop-now-playing")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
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
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(rgb(ACCENT)).truncate().child(current.title))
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
            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(format!("Up next ({})", upcoming.len())))
            .when(!upcoming.is_empty(), |d| d.child(button("queue-clear", "Clear", cx))),
    );

    if upcoming.is_empty() {
        return body.child(div().text_sm().text_color(rgb(TEXT_MUTED)).child(text("desktop-queue-empty")));
    }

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
                        .gap_2()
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
                .child(button(remove_id, "×", cx)),
        );
    }

    body
}
