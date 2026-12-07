use std::time::Duration;

use gpui_kit::{
    component::button::{Button, ButtonCustomVariant, ButtonVariants},
    prelude::*,
    *,
};

use crate::icons::bundled_glyph;

use super::super::{
    motion::OVERLAY_RISE,
    story::{StoryAction, WrappedStory},
    tokens::{hairline, TypeRole, CONTROL, PILL_RADIUS, SURFACE, WHITE},
};

#[derive(IntoElement)]
pub(in crate::ui::modals::wrapped) struct StoryChrome {
    pub story: WeakEntity<WrappedStory>,
    /// Shows the TOP 20 badge on ranking slides (TopTracks, TopAlbums, TopArtists).
    pub top20: bool,
    /// Shows the centered white Share pill (hidden on tease/transition slides).
    pub shareable: bool,
    pub share_label: &'static str,
    pub track: Option<(SharedString, SharedString)>,
    pub playing: bool,
    pub equalizer: [f32; 3],
    pub elapsed: Duration,
    pub muted: bool,
    pub first: bool,
    pub last: bool,
    pub copied: bool,
    /// Progress of the slide's line while it runs; the controls take its place afterwards.
    pub timer: Option<f32>,
    pub reveal: f32,
    pub body: AnyElement,
}

impl RenderOnce for StoryChrome {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rule = hairline(window.scale_factor());
        let back = if self.first {
            "Volver a Replay"
        } else {
            "Historia anterior"
        };
        let mute = if self.muted {
            "Activar audio"
        } else {
            "Silenciar"
        };
        let sound = if self.muted {
            "volume-off"
        } else {
            "volume-high"
        };
        let now_playing: AnyElement = self.track.map_or_else(
            || {
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(bundled_glyph("brand-mark", 28., WHITE))
                    .into_any_element()
            },
            |(title, artist)| {
                now_playing_pill(
                    &self.story,
                    title,
                    artist,
                    self.playing,
                    self.equalizer,
                    self.elapsed,
                    rule,
                )
                .into_any_element()
            },
        );
        let header = div()
            .w_full()
            .h(CONTROL)
            .flex()
            .items_center()
            .gap_2()
            .child(circle(&self.story, StoryAction::Back, back, "chevron-left"))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .child(now_playing),
            )
            .child(circle(&self.story, StoryAction::Mute, mute, sound).toggled(self.muted));

        let advance = if self.last { "Cerrar" } else { "Siguiente" };
        // Matches Spotify Wrapped: "Siguiente" label sits ABOVE the circular arrow-down button.
        let next = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(11.))
                    .line_height(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(0xfaf9f6d9))
                    .child(advance),
            )
            .child(
                control(&self.story, StoryAction::Next, advance)
                    .ghost()
                    .p_0()
                    .size(px(48.))
                    .rounded_full()
                    .border(rule)
                    .border_color(rgba(0xfaf9f624))
                    .bg(rgba(0x262626d9))
                    .child(bundled_glyph(
                        if self.last { "close" } else { "arrow-down" },
                        18.,
                        WHITE,
                    )),
            );

        let share_text = if self.copied {
            "Copiado"
        } else {
            self.share_label
        };
        let share = self.shareable.then(|| {
            div()
                .relative()
                .top(px(OVERLAY_RISE * (1. - self.reveal)))
                .opacity(self.reveal)
                .child(
                    control(&self.story, StoryAction::Share, share_text)
                        .custom(
                            ButtonCustomVariant::new(cx)
                                .foreground(SURFACE.into())
                                .hover(rgb(0xeae8e4).into())
                                .active(rgb(0xd8d6d2).into()),
                        )
                        .rounded(PILL_RADIUS)
                        .h(px(48.))
                        .px(px(22.))
                        .bg(rgb(WHITE))
                        .text_color(SURFACE)
                        .child(
                            TypeRole::Control
                                .apply(div(), px(180.))
                                .whitespace_nowrap()
                                .child(share_text),
                        ),
                )
        });

        // Matches Spotify Wrapped (02:48, 03:27, 04:19): dark translucent circle with bold white TOP / 20.
        let top20 = self.top20.then(|| {
            div()
                .absolute()
                .right_0()
                .bottom(px(2. - OVERLAY_RISE * (1. - self.reveal)))
                .opacity(self.reveal)
                .child(
                    control(&self.story, StoryAction::Top20, "Ver top 20")
                        .ghost()
                        .p_0()
                        .size(px(48.))
                        .rounded_full()
                        .border(rule)
                        .border_color(rgba(0xfaf9f624))
                        .bg(rgba(0x262626d9))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .font_family(TypeRole::Display.family())
                                .text_size(px(11.))
                                .line_height(px(12.))
                                .text_color(rgb(WHITE))
                                .child("TOP")
                                .child("20"),
                        ),
                )
        });

        let footer = div()
            .relative()
            .w_full()
            .h(footer_height(window))
            .flex_shrink_0()
            .flex()
            .items_end()
            .justify_center()
            .px(px(60.))
            .pb(px(2.))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .bottom(px(-OVERLAY_RISE * (1. - self.reveal)))
                    .opacity(self.reveal)
                    .child(next),
            )
            .children(share)
            .children(top20)
            .children(self.timer.map(|progress| {
                div()
                    .absolute()
                    .left_0()
                    .bottom(px(6.))
                    .w(relative(progress.clamp(0., 1.)))
                    .h(px(4.))
                    .rounded_full()
                    .bg(rgb(WHITE))
            }));

        div()
            .size_full()
            .flex()
            .flex_col()
            .font_family(TypeRole::Body.family())
            .child(header)
            .child(self.body)
            .child(footer)
    }
}

fn control(story: &WeakEntity<WrappedStory>, action: StoryAction, label: &'static str) -> Button {
    let story = story.clone();
    Button::new(action.element_id())
        .accessibility_label(label)
        .on_click(move |event, window, cx| {
            if event.standard_click() {
                let _ = story.update(cx, |story, cx| story.perform(action, window, cx));
                cx.stop_propagation();
            }
        })
}

fn circle(
    story: &WeakEntity<WrappedStory>,
    action: StoryAction,
    label: &'static str,
    icon: &'static str,
) -> Button {
    control(story, action, label)
        .ghost()
        .rounded(PILL_RADIUS)
        .size(CONTROL)
        .flex_shrink_0()
        .bg(rgba(0x262626b8))
        .tooltip(label)
        .child(bundled_glyph(icon, 18., WHITE))
}

fn now_playing_pill(
    story: &WeakEntity<WrappedStory>,
    title: SharedString,
    artist: SharedString,
    playing: bool,
    bars: [f32; 3],
    elapsed: Duration,
    rule: Pixels,
) -> Stateful<Div> {
    let story = story.clone();
    let label = format!("{title} · {artist}");
    // Gently marquee long track labels once after a short hold, just like Spotify's pill.
    let overflow_chars = label.chars().count().saturating_sub(24);
    let shift = if playing && overflow_chars > 0 {
        let travel = (overflow_chars as f32 * 6.5).min(180.);
        let cycle = (elapsed.as_secs_f32() % 8.5 - 1.2).max(0.);
        let sweep = (cycle / 4.8).min(1.);
        -(travel * sweep)
    } else {
        0.
    };
    let indicator = if playing {
        div()
            .flex()
            .h(px(14.))
            .items_end()
            .gap(px(2.))
            .flex_shrink_0()
            .children(
                bars.map(|height| div().w(px(2.)).h(px(height)).rounded_full().bg(rgb(WHITE))),
            )
    } else {
        div()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(bundled_glyph("play", 11., WHITE))
    };
    div()
        .id("wrapped-now-playing")
        .cursor_pointer()
        .flex()
        .min_w_0()
        .max_w(px(236.))
        .h(px(38.))
        .items_center()
        .gap_2()
        .px_3()
        .rounded(PILL_RADIUS)
        .border(rule)
        .border_color(rgba(0xfaf9f624))
        .bg(rgba(0x323232c2))
        .on_click(move |event, window, cx| {
            if event.standard_click() {
                let _ = story.update(cx, |story, cx| {
                    story.perform(StoryAction::TogglePlay, window, cx)
                });
                cx.stop_propagation();
            }
        })
        .child(indicator)
        .child(
            div().flex_1().min_w_0().overflow_hidden().child(
                TypeRole::Control
                    .apply(div(), px(200.))
                    .relative()
                    .left(px(shift))
                    .whitespace_nowrap()
                    .text_color(rgb(WHITE))
                    .child(label),
            ),
        )
}

/// The client switches to its tall layout above 740 dp; short screens keep a tighter strip.
pub(in crate::ui::modals::wrapped) fn footer_height(window: &Window) -> Pixels {
    if window.viewport_size().height > px(740.) {
        px(80.)
    } else {
        px(66.)
    }
}

pub(in crate::ui::modals::wrapped) fn equalizer(elapsed: Duration, animated: bool) -> [f32; 3] {
    if !animated {
        return [4., 7., 4.];
    }
    let phase = elapsed.as_secs_f32() / 0.267;
    let height = |bar, tick| 3. + ((bar * 733 + tick * 349) % 11) as f32;
    let tick = phase.floor() as u32;
    std::array::from_fn(|bar| {
        let from = height(bar as u32, tick);
        from + (height(bar as u32, tick + 1) - from) * phase.fract()
    })
}
