use std::time::Instant;

use gpui_kit::{
    component::{
        slider::{Slider, SliderEvent, SliderState},
        Selectable,
    },
    prelude::*,
    *,
};
use surco_core::Repeat;
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::theme::{TEXT_MUTED, TEXT_SECONDARY};

use super::{button, cover, format_time, primary_button, text, Disableable};

pub(crate) fn slider(value: f32, cx: &mut Context<SurcoApp>) -> Entity<SliderState> {
    cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001).default_value(value))
}

pub(crate) fn subscribe_slider(
    slider: &Entity<SliderState>,
    id: &'static str,
    cx: &mut Context<SurcoApp>,
) -> Subscription {
    cx.subscribe(slider, move |app, _, event, cx| {
        let (value, committed) = match event {
            SliderEvent::Change(value) => (*value, false),
            SliderEvent::Release(value) => (*value, true),
        };
        app.dispatch(
            UiAction::SliderChanged {
                id: id.into(),
                fraction: value.start().clamp(0., 1.),
                committed,
            },
            cx,
        );
    })
}

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let state = &app.bridge.state;
    let track = state.current().cloned();
    let duration = state.player.duration;
    let position = state.playhead_ms(Instant::now()) as f64 / 1000.;
    let progress = state.seek_preview.unwrap_or_else(|| {
        if duration > 0. {
            (position / duration).clamp(0., 1.) as f32
        } else {
            0.
        }
    });
    let playing = state.player.playing;
    let has_track = track.is_some();
    let shuffle = state.player.shuffle;
    let repeat = state.player.repeat;
    let repeat_label = match repeat {
        Repeat::Off => "↻",
        Repeat::All => "↻ All",
        Repeat::One => "↻ 1",
    };
    let liked = track.as_ref().is_some_and(|t| state.is_liked(&t.id));
    let volume = state.volume;
    let muted = volume <= 0.001;
    let lyrics_open = state.lyrics_open();
    let queue_open = state.panel_open && state.queue_open;
    let panel_open = state.panel_open;
    let eq_open = state.equalizer_open || matches!(state.page, surco_engine::state::Page::Equalizer);

    for (slider, value) in [(&app.seek, progress), (&app.volume, volume)] {
        if (slider.read(cx).value().start() - value).abs() >= 0.001 {
            slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
    }

    let art = app.cover(track.as_ref().and_then(|t| t.artwork_url.as_deref()));
    let current = div()
        .flex()
        .items_center()
        .gap_3()
        .w_1_4()
        .min_w_0()
        .child(cover(art, px(52.)))
        .child(if let Some(track) = track {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(track.title))
                .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).truncate().child(track.artist))
        } else {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(rgb(TEXT_MUTED))
                .child(text("desktop-nothing-playing"))
        })
        .child(button("like", if liked { "♥" } else { "♡" }, cx).disabled(!has_track));

    let controls = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(button("shuffle", "⇄", cx).selected(shuffle))
                .child(button("previous", "⏮", cx).disabled(!has_track))
                .child(
                    primary_button("play-pause", if playing { "⏸" } else { "▶" }, cx)
                        .disabled(!has_track),
                )
                .child(button("next", "⏭", cx).disabled(!has_track))
                .child(button("repeat", repeat_label, cx).selected(repeat != Repeat::Off)),
        )
        .child(
            div()
                .w_full()
                .max_w(px(540.))
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(rgb(TEXT_SECONDARY))
                .child(format_time(f64::from(progress) * duration))
                .child(
                    div().flex_1().min_w_0().child(
                        Slider::new(&app.seek)
                            .disabled(!has_track || duration <= 0.)
                            .accessibility_label(text("mobile-playback-position")),
                    ),
                )
                .child(format_time(duration)),
        );

    let extras = div()
        .w_1_4()
        .flex()
        .items_center()
        .justify_end()
        .gap_1()
        .child(button("lyrics", "Lyrics", cx).selected(lyrics_open))
        .child(button("queue", "Queue", cx).selected(queue_open))
        .child(button("equalizer", "EQ", cx).selected(eq_open))
        .child(button("cinema", "⛶", cx).disabled(!has_track))
        .child(button("toggle-panel-open", if panel_open { "»" } else { "«" }, cx))
        .child(button("mute", if muted { "🔇" } else { "🔊" }, cx))
        .child(
            div()
                .w(px(76.))
                .child(Slider::new(&app.volume).accessibility_label(text("native-volume"))),
        );

    div()
        .h(px(80.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .child(current)
        .child(controls)
        .child(extras)
}
