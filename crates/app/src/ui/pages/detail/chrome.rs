use std::{cell::Cell, rc::Rc, sync::Arc, time::Instant};

use gpui_kit::{
    component::button::{Button, ButtonVariants},
    prelude::*,
    *,
};
use surco_engine::{Color, UiAction};

use crate::{
    host::SurcoApp,
    icons::glyph,
    theme::{
        encore, ACCENT, ACCENT_HOVER, BG_CANVAS, BG_SURFACE, DISPLAY_FONT, PANEL_RADIUS,
        TEXT_PRIMARY,
    },
    ui::{mobile::detail_back, mobile_layout, page_scrollbar, smooth_wheel, text},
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

const ARTIST_HERO_HEIGHT: f32 = 344.;

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Photo alpha under the tint: fully washed by the halfway point of the scroll range.
fn hero_photo_fade(scrolled: Pixels, height: Pixels) -> f32 {
    let distance = (height - px(encore::TOP_BAR_HEIGHT)).max(px(1.));
    smoothstep((scrolled / (distance * 0.5)).clamp(0., 1.))
}

/// Tint alpha covering the title block: zero until 45% of the range, fully opaque by 90%.
fn title_cover(scrolled: Pixels, height: Pixels) -> f32 {
    let distance = (height - px(encore::TOP_BAR_HEIGHT)).max(px(1.));
    let start = distance * 0.45;
    smoothstep(((scrolled - start) / start).clamp(0., 1.))
}

/// Phone bar opacity: zero until the action bar passes the top, fully opaque 64px of scroll later.
fn phone_header_fade(action_bottom: Pixels, viewport_top: Pixels) -> f32 {
    ((viewport_top - action_bottom) / px(64.)).clamp(0., 1.)
}

pub(super) fn artist_hero(
    title: String,
    subscribers: Option<String>,
    art: Option<Arc<Image>>,
    tint: Option<Color>,
    reduce_motion: bool,
) -> Div {
    let phone = mobile_layout();
    let wash = tinted_surface(tint);
    let radius = px(if phone { 0. } else { PANEL_RADIUS });
    let top_corners = Corners {
        top_left: radius,
        top_right: radius,
        ..Corners::default()
    };
    div()
        .relative()
        .w_full()
        .h(px(if phone {
            264. + crate::safe_area().0
        } else {
            ARTIST_HERO_HEIGHT
        }))
        .flex_shrink_0()
        .rounded_t(radius)
        .overflow_hidden()
        .bg(wash)
        .when_some(art, |d, image| {
            d.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded_t(radius)
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_t(radius)
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0x00000005), 0.),
                        linear_color_stop(rgba(0x00000085), 1.),
                    )),
            )
            .when(!reduce_motion, |d| {
                d.child(
                    canvas(
                        |bounds, window, _| {
                            hero_photo_fade(
                                window.content_mask().bounds.top() - bounds.top(),
                                bounds.size.height,
                            )
                        },
                        move |bounds, fade, window, _| {
                            if fade > 0. {
                                window.paint_quad(quad(
                                    bounds,
                                    top_corners,
                                    wash.opacity(fade),
                                    0.,
                                    transparent_black(),
                                    BorderStyle::default(),
                                ));
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(96.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(wash.opacity(0.), 0.),
                        linear_color_stop(wash, 1.),
                    )),
            )
        })
        .child(
            div()
                .absolute()
                .left_6()
                .right_6()
                .bottom_6()
                .when(phone, |d| d.left_4().right_4().bottom_4())
                .flex()
                .flex_col()
                .gap_2()
                .text_color(rgb(TEXT_PRIMARY))
                .when(!phone, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(0xFFFFFFE6))
                            .child(text("common-artist")),
                    )
                })
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_size(px(if phone { 38. } else { 80. }))
                        .line_height(px(if phone { 42. } else { 86. }))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .when(phone, |d| d.line_clamp(2))
                        .when(!phone, |d| d.truncate())
                        .child(title),
                )
                .when_some(
                    subscribers.filter(|value| !value.trim().is_empty()),
                    |d, value| {
                        d.child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(0xFFFFFFE6))
                                .child(value),
                        )
                    },
                ),
        )
        // Last child: the tint is painted over the title, so it fades out as the text would.
        .when(!reduce_motion, |d| {
            d.child(
                canvas(
                    |bounds, window, _| {
                        title_cover(
                            window.content_mask().bounds.top() - bounds.top(),
                            bounds.size.height,
                        )
                    },
                    move |bounds, cover, window, _| {
                        if cover > 0. {
                            window.paint_quad(quad(
                                bounds,
                                top_corners,
                                wash.opacity(cover),
                                0.,
                                transparent_black(),
                                BorderStyle::default(),
                            ));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
        })
}

/// Replace the list hero's terminal canvas color with the exact first stop of the wash below.
/// The profile and song heroes keep their standalone background.
pub(super) fn list_hero(hero: Div, tint: Option<Color>) -> Div {
    let top = tint.map_or(rgba(0x3B3E44CC), |c| {
        rgba(u32::from_be_bytes([c.r, c.g, c.b, 0x99]))
    });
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
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(256.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(tinted_surface(tint), 0.),
                    linear_color_stop(rgb(BG_SURFACE), 1.),
                )),
        )
        .child(action_bar)
        .child(body)
}

/// Spotify's sticky table head is 36px tall.
const TABLE_HEAD_HEIGHT: f32 = 36.;

/// The head sticks under the page header while the table runs past it.
fn table_stuck(table_top: Pixels, table_bottom: Pixels, viewport_top: Pixels) -> bool {
    let header_bottom = viewport_top + px(encore::TOP_BAR_HEIGHT);
    table_top <= header_bottom && table_bottom >= header_bottom + px(TABLE_HEAD_HEIGHT)
}

pub(in crate::ui::pages) struct DetailChrome {
    id: SharedString,
    action_bottom: Rc<Cell<Option<Pixels>>>,
    /// Stuck flag plus the instant it last flipped, which drives the header fade.
    stuck: Rc<Cell<(bool, Instant)>>,
    scroll: ScrollHandle,
    bottom_clearance: f32,
    /// Whether a track table's head is stuck under the page header, as measured last frame.
    table_stuck: Rc<Cell<bool>>,
    /// Phone bar opacity from the scroll position, as measured last frame.
    fade: Rc<Cell<f32>>,
    /// The stuck copy of a table head, drawn above the content and below the page header.
    sticky: Option<AnyElement>,
}

impl DetailChrome {
    pub(super) fn new(
        id: String,
        app: &SurcoApp,
        window: &mut Window,
        cx: &mut Context<SurcoApp>,
    ) -> Self {
        let id = SharedString::from(id);
        let state = window.use_keyed_state(id.clone(), cx, |_, _| {
            Rc::new(Cell::new((false, Instant::now())))
        });
        let scroll =
            window.use_keyed_state(SharedString::from(format!("{id}-scroll")), cx, |_, _| {
                ScrollHandle::default()
            });
        let table =
            window.use_keyed_state(SharedString::from(format!("{id}-table")), cx, |_, _| {
                Rc::new(Cell::new(false))
            });
        let fade = window.use_keyed_state(SharedString::from(format!("{id}-fade")), cx, |_, _| {
            Rc::new(Cell::new(0.))
        });
        Self {
            id,
            action_bottom: Rc::new(Cell::new(None)),
            stuck: state.read(cx).clone(),
            scroll: scroll.read(cx).clone(),
            bottom_clearance: if mobile_layout() {
                crate::ui::mobile::bottom_clearance(&app.bridge.state)
            } else {
                0.
            },
            table_stuck: table.read(cx).clone(),
            fade: fade.read(cx).clone(),
            sticky: None,
        }
    }

    pub(in crate::ui::pages) fn scroll_handle(&self) -> ScrollHandle {
        self.scroll.clone()
    }

    /// The table, measured at paint time: while its head is stuck, `sticky_row` draws the copy.
    pub(super) fn track_table(&self, table: Div) -> Div {
        let stuck = self.table_stuck.clone();
        table.relative().child(
            canvas(
                move |bounds, window, _| {
                    let now = table_stuck(
                        bounds.top(),
                        bounds.bottom(),
                        window.content_mask().bounds.top(),
                    );
                    if stuck.get() != now {
                        stuck.set(now);
                        window.on_next_frame(|window, _| window.refresh());
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }

    /// Sets the head of the table as the copy to draw while it is stuck: `row` at the table's
    /// `inset`, under the page header.
    pub(super) fn sticky_row(&mut self, row: Div, inset: f32) {
        self.sticky = self.table_stuck.get().then(|| {
            div()
                .absolute()
                .top(px(encore::TOP_BAR_HEIGHT))
                .left_0()
                .right_0()
                .px(px(inset))
                .bg(rgb(0x1F1F1F))
                .shadow(vec![BoxShadow {
                    color: rgb(0x181818).into(),
                    offset: point(px(0.), px(-1.)),
                    blur_radius: px(0.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .child(row)
                .into_any_element()
        });
    }

    pub(super) fn track_action_bar(&self, bar: Div) -> Div {
        let (action_bottom, scroll) = (self.action_bottom.clone(), self.scroll.clone());
        bar.relative().child(
            canvas(
                // Kept against the page's content, not the window: a bar flung out of view stops
                // being measured, and its last place must still follow the scroll.
                move |bounds, _, _| action_bottom.set(Some(bounds.bottom() - scroll.offset().y)),
                |_, _, _, _| {},
            )
            .absolute()
            .bottom_0()
            .left_0()
            .size(px(0.)),
        )
    }

    pub(super) fn render(
        mut self,
        content: Div,
        title: String,
        tint: Option<Color>,
        playing_here: bool,
        reduce_motion: bool,
        window: &mut Window,
        cx: &mut Context<SurcoApp>,
    ) -> Div {
        let phone = mobile_layout();
        let top = if phone { crate::safe_area().0 } else { 0. };
        // Spotify motion: 0.3s, cubic-bezier(.3,0,0,1) approximated by an ease-out cubic.
        let (stuck, flipped_at) = self.stuck.get();
        let fade = self.fade.get();
        let eased = if reduce_motion || phone {
            1.
        } else {
            let t = (flipped_at.elapsed().as_secs_f32() / 0.3).min(1.);
            if t < 1. {
                window.request_animation_frame();
            }
            1. - (1. - t).powi(3)
        };
        let opacity = if phone {
            fade
        } else if stuck {
            eased
        } else {
            1. - eased
        };
        let header = (opacity > 0.).then(|| {
            let action = sticky_play_action(playing_here);
            let label = if playing_here {
                text("common-pause")
            } else {
                text("common-play")
            };
            let play = if phone { 40. } else { encore::CONTROL_BASE };
            let button = div()
                .id("sticky-page-play")
                .size(px(play))
                .flex_shrink_0()
                .rounded_full()
                .bg(rgb(ACCENT))
                .hover(|s| s.bg(rgb(ACCENT_HOVER)))
                .active(|s| s.bg(rgb(encore::BRIGHT_ACCENT_PRESS)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .when(!crate::ui::mobile_layout(), |d| {
                    d.tooltip(crate::icons::spotify_tip(label.into()))
                })
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: action.into() }, cx);
                }))
                .child(glyph(
                    if playing_here { "pause" } else { "play" },
                    18.,
                    BG_CANVAS,
                ));
            let bar = if phone { 56. } else { encore::TOP_BAR_HEIGHT };
            let header = div()
                .id("sticky-detail-header")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(bar + top))
                .rounded_t(px(if phone { 0. } else { PANEL_RADIUS }))
                .when(phone, |d| d.pl(px(4.)).pr(px(8.)).pt(px(top)))
                .when(!phone, |d| d.px_6())
                // Only a mostly-visible bar blocks taps; a fading one lets them through.
                .when(phone && opacity >= 0.5, |d| d.occlude())
                .bg(tinted_surface(tint))
                .flex()
                .items_center()
                .gap_4()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
            let title = div()
                .min_w_0()
                .when(phone, |d| {
                    d.flex_1()
                        .text_center()
                        .text_size(px(16.))
                        .line_height(px(20.))
                })
                .when(!phone, |d| d.text_size(px(24.)).line_height(px(28.)))
                .font_weight(FontWeight::BOLD)
                .truncate()
                .child(title);
            let header = if phone {
                let back = Button::new("sticky-detail-back")
                    .text()
                    .size(px(48.))
                    .p_0()
                    .rounded_full()
                    .accessibility_label(text("common-back"))
                    .child(glyph("chevron-left", 20., TEXT_PRIMARY))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "back".into() }, cx);
                    }));
                header.child(back).child(title).child(button)
            } else {
                header.child(button).child(title)
            };
            header.opacity(opacity).into_any_element()
        });

        let scroll = div()
            .id(self.id.clone())
            .size_full()
            .overflow_y_scroll()
            // A sideways swipe (a shelf, the chips) never scrolls the page down.
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .child(content.w_full().min_w_0())
            .when(phone, |d| d.child(div().h(px(self.bottom_clearance))));
        let wheel = (!reduce_motion)
            .then(|| smooth_wheel(self.id.clone(), self.scroll.clone(), window, cx));
        div()
            .relative()
            .size_full()
            // A click on the page, off the rows, lets the selected row go.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    if app.bridge.state.selected_row.is_some() {
                        app.dispatch(
                            UiAction::Clicked {
                                id: "deselect".into(),
                            },
                            cx,
                        );
                    }
                }),
            )
            // The glide sets the offset before the scroll view and its scrollbar prepaint.
            .children(wheel)
            .child(scroll)
            .child(page_scrollbar(format!("{}-bar", self.id), &self.scroll))
            .children(self.sticky.take())
            .child(
                // Read after the scrollable child has applied its current offset to the marker.
                canvas(
                    move |bounds, window, _| {
                        if let Some(bottom) = self
                            .action_bottom
                            .get()
                            .map(|bottom| bottom + self.scroll.offset().y)
                        {
                            let viewport_top = bounds.top() + px(top);
                            let stuck = passed_action_bar(bottom, viewport_top);
                            if self.stuck.get().0 != stuck {
                                self.stuck.set((stuck, Instant::now()));
                                window.on_next_frame(|window, _| window.refresh());
                                window.request_animation_frame();
                            }
                            let fade = phone_header_fade(bottom, viewport_top);
                            if phone && self.fade.get() != fade {
                                self.fade.set(fade);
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
            .when(phone && top > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(top + 36.))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(rgba(0x000000A0), 0.),
                            linear_color_stop(rgba(0x00000000), 1.),
                        )),
                )
            })
            // The floating back button fades out under the bar as the bar fades in.
            .when(phone && fade < 1., |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(1. - fade)
                        .child(detail_back(cx)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{
        hero_photo_fade, passed_action_bar, phone_header_fade, sticky_play_action, title_cover,
    };

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn phone_header_fades_in_over_64px_after_the_action_bar_passes_the_top() {
        // The action bar's bottom sits `past` px above the viewport top once it has scrolled past.
        let fade_at = |past: f32| phone_header_fade(px(80. - past), px(80.));
        assert_eq!(fade_at(-10.), 0.);
        assert_eq!(fade_at(0.), 0.);
        assert!(near(fade_at(32.), 0.5));
        assert_eq!(fade_at(64.), 1.);
        assert_eq!(fade_at(200.), 1.);
    }

    #[test]
    fn artist_photo_fades_fully_into_the_tint_by_half_the_scroll_range() {
        // Hero 344px, header 64px, so the scroll range is 280px and half of it is 140px.
        let fade_at = |scrolled| hero_photo_fade(px(scrolled), px(344.));
        assert_eq!(fade_at(-20.), 0.);
        assert_eq!(fade_at(0.), 0.);
        assert!(near(fade_at(70.), 0.5));
        assert_eq!(fade_at(140.), 1.);
        assert_eq!(fade_at(344.), 1.);
    }

    #[test]
    fn artist_title_is_covered_only_after_the_first_45_percent_of_the_scroll() {
        // Range 280px: covering starts at 126px and is complete at 252px (90%).
        let cover_at = |scrolled| title_cover(px(scrolled), px(344.));
        assert_eq!(cover_at(0.), 0.);
        assert!(near(cover_at(126.), 0.));
        assert!(near(cover_at(189.), 0.5));
        assert!(near(cover_at(252.), 1.));
        assert_eq!(cover_at(344.), 1.);
    }

    #[test]
    fn sticky_header_replaces_action_bar_only_when_it_leaves_the_viewport() {
        assert!(!passed_action_bar(px(81.), px(80.)));
        assert!(passed_action_bar(px(80.), px(80.)));
        assert!(passed_action_bar(px(79.), px(80.)));
        assert!(!passed_action_bar(px(81.), px(80.)));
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
            explicit: false,
        };
        let mut state = State::default();
        state.page = Page::Song(track.clone());
        let mut click = |id: &str| state.update(&UiAction::Clicked { id: id.into() });
        assert!(matches!(
            click(sticky_play_action(true)).as_slice(),
            [Command::PlayPause]
        ));
        let starts_song = |commands: Vec<Command>| {
            assert!(
                matches!(commands.as_slice(), [Command::PlayList { tracks, index: 0 }] if tracks == std::slice::from_ref(&track))
            );
        };
        starts_song(click(sticky_play_action(false)));
        starts_song(click("page-play"));
    }
}
