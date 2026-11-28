use std::time::Instant;

use gpui_kit::{component::slider::{Slider, SliderEvent, SliderState}, component::Selectable, prelude::*, *};
use surco_engine::UiAction;

use crate::{host::SurcoApp, theme::{TEXT_MUTED, TEXT_SECONDARY}};
use super::{button, cover, text, Disableable};

pub(crate) fn slider(value: f32, cx: &mut Context<SurcoApp>) -> Entity<SliderState> {
    cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001).default_value(value))
}

pub(crate) fn subscribe_slider(slider: &Entity<SliderState>, id: &'static str, cx: &mut Context<SurcoApp>) -> Subscription {
    cx.subscribe(slider, move |app, _, event, cx| {
        let (value, committed) = match event {
            SliderEvent::Change(value) => (*value, false),
            SliderEvent::Release(value) => (*value, true),
        };
        app.dispatch(UiAction::SliderChanged { id: id.into(), fraction: value.start().clamp(0., 1.), committed }, cx);
    })
}

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let state = &app.bridge.state;
    let track = state.current().cloned();
    let duration = state.player.duration;
    let position = state.playhead_ms(Instant::now()) as f64 / 1000.;
    let progress = state.seek_preview.unwrap_or_else(|| if duration > 0. { (position / duration).clamp(0., 1.) as f32 } else { 0. });
    let playing = state.player.playing;
    let has_track = track.is_some();
    let shuffle = state.player.shuffle;
    let repeat = state.player.repeat != Default::default();
    let liked = track.as_ref().is_some_and(|track| state.is_liked(&track.id));
    let volume = state.volume;

    for (slider, value) in [(&app.seek, progress), (&app.volume, volume)] {
        if (slider.read(cx).value().start() - value).abs() >= 0.001 {
            slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
    }
    let art = app.cover(track.as_ref().and_then(|track| track.artwork_url.as_deref()));
    let current = div().flex().items_center().gap_2().w_1_4().min_w_0()
        .child(cover(art, px(48.)))
        .child(if let Some(track) = track {
            div().min_w_0().flex().flex_col()
                .child(div().truncate().child(track.title))
                .child(div().truncate().text_sm().text_color(rgb(TEXT_SECONDARY)).child(track.artist))
        } else {
            div().min_w_0().truncate().text_sm().text_color(rgb(TEXT_MUTED)).child(text("desktop-nothing-playing"))
        })
        .child(button("like", if liked { "♥" } else { "♡" }, cx).disabled(!has_track));
    let controls = div().flex_1().min_w_0().flex().flex_col().items_center()
        .child(div().flex().items_center()
            .child(button("shuffle", if shuffle { text("desktop-shuffle-off") } else { text("desktop-shuffle-on") }, cx).selected(shuffle))
            .child(button("previous", "⏮", cx).disabled(!has_track))
            .child(button("play-pause", if playing { text("common-pause") } else { text("common-play") }, cx).disabled(!has_track))
            .child(button("next", "⏭", cx).disabled(!has_track))
            .child(button("repeat", text("desktop-repeat"), cx).selected(repeat)))
        .child(div().w_full().max_w(px(520.)).flex().items_center().gap_2().text_xs().text_color(rgb(TEXT_SECONDARY))
            .child(clock(f64::from(progress) * duration))
            .child(div().flex_1().min_w_0().child(Slider::new(&app.seek).disabled(!has_track || duration <= 0.).accessibility_label(text("mobile-playback-position"))))
            .child(clock(duration)));
    let extras = div().flex().items_center().justify_end()
        .child(button("lyrics", text("desktop-lyrics"), cx))
        .child(button("queue", text("desktop-queue"), cx))
        .child(button("equalizer", "EQ", cx))
        .when(!app.bridge.state.panel_open, |extras| extras.child(button("toggle-panel-open", "»", cx)))
        .child(div().w(px(64.)).child(Slider::new(&app.volume).accessibility_label(text("native-volume"))));
    div().h(px(80.)).flex_shrink_0().flex().items_center().gap_2().px_3()
        .child(current).child(controls).child(extras)
}

fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
