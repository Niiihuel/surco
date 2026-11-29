use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui_kit::{
    component::{scroll::ScrollableElement, tooltip::Tooltip},
    prelude::*,
    *,
};
use surco_engine::{Color, UiAction};

use crate::{
    host::SurcoApp,
    icons::glyph,
    theme::{encore, ACCENT, ACCENT_HOVER, BG_CANVAS, BG_SURFACE, DISPLAY_FONT, TEXT_PRIMARY},
    ui::text,
};

fn passed_action_bar(action_bottom: Pixels, viewport_top: Pixels) -> bool {
    action_bottom <= viewport_top
}

fn sticky_play_action(playing_here: bool) -> &'static str {
    if playing_here {
        "play-pause"
    } else {
        "stuck-play"
    }
}

fn fade_sticky_header(reduce_motion: bool) -> bool {
    !reduce_motion
}

fn tinted_surface(tint: Option<Color>) -> Rgba {
    tint.map_or_else(
        || rgb(encore::BACKGROUND_HIGHLIGHT),
        |c| {
            // Keep the artwork's hue, while keeping white text legible over bright artwork.
            let shade = |channel: u8| (u32::from(channel) + 18) / 3;
            rgb(shade(c.r) << 16 | shade(c.g) << 8 | shade(c.b))
        },
    )
}

pub(super) fn artist_hero(
    title: String,
    subscribers: Option<String>,
    art: Option<Arc<Image>>,
    tint: Option<Color>,
) -> Div {
    let wash = tinted_surface(tint);
    div()
        .relative()
        .w_full()
        .h(px(360.))
        .overflow_hidden()
        .bg(rgb(encore::BACKGROUND_ELEVATED_HIGHLIGHT))
        .when_some(art, |d, image| {
            d.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
        })
        // Keep the top half of the artist portrait vivid; darken smoothly into the wash below.
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(230.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x00000000), 0.),
                    linear_color_stop(wash, 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .left_6()
                .right_6()
                .bottom_6()
                .flex()
                .flex_col()
                .gap_2()
                .text_color(rgb(TEXT_PRIMARY))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(0xFFFFFFE6))
                        .child(text("common-artist")),
                )
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(80.))
                        .line_height(px(86.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .truncate()
                        .child(title),
                )
                .when_some(subscribers.filter(|value| !value.trim().is_empty()), |d, value| {
                    d.child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgba(0xFFFFFFE6)).child(value))
                }),
        )
}

/// Replace the list hero's terminal canvas color with the exact first stop of the wash below.
/// The profile and song heroes keep their standalone background.
pub(super) fn list_hero(hero: Div, tint: Option<Color>) -> Div {
    let top = tint.map_or(rgba(0x3B3E44CC), |c| rgba(u32::from_be_bytes([c.r, c.g, c.b, 0x99])));
    hero.bg(linear_gradient(
        180.,
        linear_color_stop(top, 0.),
        linear_color_stop(tinted_surface(tint), 1.),
    ))
}

pub(super) fn detail_wash(action_bar: Div, body: Div, tint: Option<Color>) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .child(div().absolute().top_0().left_0().right_0().h(px(256.)).bg(linear_gradient(
            180.,
            linear_color_stop(tinted_surface(tint), 0.),
            linear_color_stop(rgb(BG_SURFACE), 1.),
        )))
        .child(action_bar)
        .child(body)
}

pub(super) struct DetailChrome {
    id: SharedString,
    action_bottom: Rc<Cell<Option<Pixels>>>,
    stuck: Rc<Cell<bool>>,
}

impl DetailChrome {
    pub(super) fn new(id: String, window: &mut Window, cx: &mut Context<SurcoApp>) -> Self {
        let id = SharedString::from(id);
        let state = window.use_keyed_state(id.clone(), cx, |_, _| Rc::new(Cell::new(false)));
        Self {
            id,
            action_bottom: Rc::new(Cell::new(None)),
            stuck: state.read(cx).clone(),
        }
    }

    pub(super) fn track_action_bar(&self, bar: Div) -> Div {
        let action_bottom = self.action_bottom.clone();
        bar.relative().child(
            canvas(
                move |bounds, _, _| action_bottom.set(Some(bounds.bottom())),
                |_, _, _, _| {},
            )
            .absolute()
            .bottom_0()
            .left_0()
            .size(px(0.)),
        )
    }

    pub(super) fn render(
        self,
        content: Div,
        title: String,
        tint: Option<Color>,
        playing_here: bool,
        reduce_motion: bool,
        cx: &mut Context<SurcoApp>,
    ) -> Div {
        let header = self.stuck.get().then(|| {
            let action = sticky_play_action(playing_here);
            let label = if playing_here {
                text("common-pause")
            } else {
                text("common-play")
            };
            let button = div()
                .id("sticky-page-play")
                .size(px(encore::CONTROL_BASE))
                .flex_shrink_0()
                .rounded_full()
                .bg(rgb(ACCENT))
                .hover(|s| s.bg(rgb(ACCENT_HOVER)))
                .active(|s| s.bg(rgb(encore::BRIGHT_ACCENT_PRESS)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: action.into() }, cx);
                }))
                .child(glyph(if playing_here { "pause" } else { "play" }, 18., BG_CANVAS));
            let header = div()
                .id("sticky-detail-header")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(encore::TOP_BAR_HEIGHT))
                .px_6()
                .bg(tinted_surface(tint))
                .flex()
                .items_center()
                .gap_4()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(button)
                .child(
                    div().min_w_0().text_lg().font_weight(FontWeight::BOLD).truncate().child(title),
                );
            if fade_sticky_header(reduce_motion) {
                header.with_animation(
                    "sticky-page-fade",
                    Animation::new(encore::MOTION_FAST).with_easing(ease_in_out),
                    |header, progress| header.opacity(progress),
                ).into_any_element()
            } else {
                header.into_any_element()
            }
        });

        div()
            .relative()
            .size_full()
            .child(div().id(self.id).size_full().child(content).overflow_y_scrollbar())
            .child(
                // Read after the scrollable child has applied its current offset to the marker.
                canvas(
                    move |bounds, window, _| {
                        if let Some(bottom) = self.action_bottom.get() {
                            let stuck = passed_action_bar(bottom, bounds.top());
                            if self.stuck.replace(stuck) != stuck {
                                window.on_next_frame(|window, _| window.refresh());
                                window.request_animation_frame();
                            }
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size(px(0.)),
            )
            .children(header)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{fade_sticky_header, passed_action_bar, sticky_play_action};

    #[test]
    fn sticky_header_replaces_action_bar_only_when_it_leaves_the_viewport() {
        assert!(!passed_action_bar(px(81.), px(80.)));
        assert!(passed_action_bar(px(80.), px(80.)));
        assert!(passed_action_bar(px(79.), px(80.)));
        assert!(!passed_action_bar(px(81.), px(80.)));
    }

    #[test]
    fn sticky_header_only_animates_when_motion_is_allowed() {
        assert!(fade_sticky_header(false));
        assert!(!fade_sticky_header(true));
    }

    #[test]
    fn sticky_button_starts_the_page_or_pauses_its_active_playback() {
        use surco_core::Track;
        use surco_engine::{
            backend::Command,
            state::{Page, State},
            UiAction,
        };

        let track = Track {
            id: "song".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            artist_id: None,
            album: None,
            album_id: None,
            artwork_url: None,
            duration_ms: 0,
        };
        let mut state = State::default();
        state.page = Page::Song(track.clone());
        let mut click = |id: &str| state.update(&UiAction::Clicked { id: id.into() });
        assert!(matches!(click(sticky_play_action(true)).as_slice(), [Command::PlayPause]));
        let starts_song = |commands: Vec<Command>| {
            assert!(matches!(commands.as_slice(), [Command::PlayList { tracks, index: 0 }] if tracks == std::slice::from_ref(&track)));
        };
        starts_song(click(sticky_play_action(false)));
        starts_song(click("page-play"));
    }
}
