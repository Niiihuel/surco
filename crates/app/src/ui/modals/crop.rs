use std::{cell::Cell, rc::Rc};

use surco_engine::state::{share_link, Confirm};

use super::*;

pub(super) fn render(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let Some(crop) = &app.bridge.state.cropping else {
        return column();
    };
    let raster = crop.image.clone();
    let (width, height) = (crop.width.max(1) as f32, crop.height.max(1) as f32);
    let (x, y, zoom, side) = (crop.x, crop.y, crop.zoom, crop.side());
    let scale = 250.0 / width.max(height);
    let (w, h, frame) = (width * scale, height * scale, side * scale);
    let image = app.image_for(&raster);
    column()
        .child(title(text("common-crop-title")))
        .child(detail(text("common-crop-detail")))
        .child(
            div().flex().justify_center().child(
                div()
                    .relative()
                    .w(px(w))
                    .h(px(h))
                    .overflow_hidden()
                    .child(img(image).size_full().object_fit(ObjectFit::Fill))
                    .child(
                        div()
                            .absolute()
                            .left(px(x * w - frame / 2.0))
                            .top(px(y * h - frame / 2.0))
                            .size(px(frame))
                            .border_2()
                            .border_color(rgb(TEXT_PRIMARY)),
                    ),
            ),
        )
        .child(
            row()
                .child(detail(text("common-crop-move")))
                .child(position("left", "←", x - 0.04, y, cx))
                .child(position("right", "→", x + 0.04, y, cx))
                .child(position("up", "↑", x, y - 0.04, cx))
                .child(position("down", "↓", x, y + 0.04, cx)),
        )
        .child(row().child(detail(text("common-crop-zoom"))).child(adjust(
            "crop-zoom",
            format!("{:.0}%", (1.0 - zoom * 0.75) * 100.0),
            zoom,
            0.0,
            1.0,
            0.05,
            cx,
        )))
        .child(
            actions()
                .child(button("crop-cancel", text("common-cancel"), cx))
                .child(primary_button("crop-done", text("common-crop-done"), cx)),
        )
}

/// The phone's crop screen: the picture fills the width, the frame is dragged over it,
/// and a zoom bar sets how much of the picture it takes.
pub(super) fn screen(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(crop) = &app.bridge.state.cropping else {
        return div();
    };
    let raster = crop.image.clone();
    let (width, height) = (crop.width.max(1) as f32, crop.height.max(1) as f32);
    let (x, y, zoom, side) = (crop.x, crop.y, crop.zoom, crop.side());
    let image = app.image_for(&raster);
    let (top, bottom) = crate::safe_area();
    let viewport = window.viewport_size();
    let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
    // Top bar, photo, then the zoom row and the hint at the foot.
    let (photo_top, photo_bottom) = (top + 48., vh - bottom - 108.);
    let mut w = vw - 32.;
    let mut h = w * height / width;
    if h > photo_bottom - photo_top {
        h = photo_bottom - photo_top;
        w = h * width / height;
    }
    let (ox, oy) = (
        (vw - w) / 2.,
        photo_top + (photo_bottom - photo_top - h) / 2.,
    );
    let frame = side * w / width;
    let (fx, fy) = (x * w - frame / 2., y * h - frame / 2.);
    let mask = rgba(0x000000A6);
    let mask_rect = |l: f32, t: f32, r: f32, b: f32| {
        div()
            .absolute()
            .left(px(l))
            .top(px(t))
            .w(px((r - l).max(0.)))
            .h(px((b - t).max(0.)))
            .bg(mask)
    };

    // The frame's start is remembered per window, since the drag spans many frames.
    let drag = window.use_keyed_state("crop-drag", cx, |_, _| {
        Rc::new(Cell::new(None::<(f32, f32)>))
    });
    let drag = drag.read(cx).clone();
    let app_weak = cx.weak_entity();
    let touch = canvas(
        |bounds, _, _| bounds,
        move |_, bounds, window, _| {
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                if event.phase == TouchPhase::Started {
                    if bounds.contains(&event.start_position) {
                        window.prevent_default();
                        drag.set(Some((x, y)));
                    }
                    return;
                }
                let Some((from_x, from_y)) = drag.get() else {
                    return;
                };
                let committed = event.phase != TouchPhase::Moved;
                if committed {
                    drag.set(None);
                }
                let dx = f32::from(event.position.x) - f32::from(event.start_position.x);
                let dy = f32::from(event.position.y) - f32::from(event.start_position.y);
                let (x, y) = (
                    (from_x + dx / w).clamp(0., 1.),
                    (from_y + dy / h).clamp(0., 1.),
                );
                let _ = app_weak.update(cx, |app, cx| {
                    app.dispatch(
                        UiAction::AreaSliderChanged {
                            id: "crop-area".into(),
                            x,
                            y,
                            committed,
                        },
                        cx,
                    )
                });
            });
        },
    )
    .absolute()
    .inset_0();
    let picture = div()
        .absolute()
        .left(px(ox))
        .top(px(oy))
        .w(px(w))
        .h(px(h))
        .overflow_hidden()
        .child(img(image).size_full().object_fit(ObjectFit::Fill))
        .child(mask_rect(0., 0., w, fy))
        .child(mask_rect(0., fy + frame, w, h))
        .child(mask_rect(0., fy, fx, fy + frame))
        .child(mask_rect(fx + frame, fy, w, fy + frame))
        .child(
            div()
                .absolute()
                .left(px(fx))
                .top(px(fy))
                .size(px(frame))
                .border_2()
                .border_color(rgb(TEXT_PRIMARY)),
        )
        .child(touch);

    let zoom_step = |id: &'static str, label: &'static str, fraction: f32, cx: &mut Cx<'_>| {
        div()
            .id(id)
            .size(px(40.))
            .flex_shrink_0()
            .rounded_full()
            .bg(rgb(0x2A2A2A))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(22.))
            .text_color(rgb(TEXT_PRIMARY))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(
                    UiAction::SliderChanged {
                        id: "crop-zoom".into(),
                        fraction: fraction.clamp(0., 1.),
                        committed: true,
                    },
                    cx,
                )
            }))
            .child(label)
    };
    let zoom_row = div()
        .absolute()
        .left_4()
        .right_4()
        .top(px(vh - bottom - 92.))
        .h(px(40.))
        .flex()
        .items_center()
        .gap_3()
        .child(zoom_step("crop-zoom-out", "−", zoom - 0.1, cx))
        .child(
            div()
                .flex_1()
                .h(px(4.))
                .rounded_full()
                .bg(rgba(0xFFFFFF33))
                .child(
                    div()
                        .h_full()
                        .w(relative(zoom))
                        .rounded_full()
                        .bg(rgb(TEXT_PRIMARY)),
                ),
        )
        .child(zoom_step("crop-zoom-in", "+", zoom + 0.1, cx));

    let bar = div()
        .absolute()
        .top(px(top))
        .left_0()
        .right_0()
        .h(px(48.))
        .px_4()
        .flex()
        .items_center()
        .child(
            div()
                .id("crop-cancel")
                .w(px(96.))
                .h(px(48.))
                .flex()
                .items_center()
                .cursor_pointer()
                .text_color(rgb(TEXT_PRIMARY))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "crop-cancel".into(),
                        },
                        cx,
                    )
                }))
                .child(text("common-cancel")),
        )
        .child(
            div()
                .flex_1()
                .text_center()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .child(text("common-crop-title")),
        )
        .child(
            div()
                .id("crop-done")
                .w(px(96.))
                .h(px(48.))
                .flex()
                .items_center()
                .justify_end()
                .cursor_pointer()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "crop-done".into(),
                        },
                        cx,
                    )
                }))
                .child(text("common-crop-done")),
        );
    let hint = div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(vh - bottom - 36.))
        .h(px(20.))
        .text_sm()
        .text_center()
        .text_color(rgba(0xFFFFFFB3))
        .child(text("mobile-crop-hint"));

    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgb(0x000000))
        .child(bar)
        .child(picture)
        .child(zoom_row)
        .child(hint)
}

fn position(direction: &str, label: &str, x: f32, y: f32, cx: &mut Cx<'_>) -> Button {
    Button::new(format!("crop-area:{direction}"))
        .small()
        .ghost()
        .label(label.to_owned())
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(
                UiAction::AreaSliderChanged {
                    id: "crop-area".into(),
                    x: x.clamp(0.0, 1.0),
                    y: y.clamp(0.0, 1.0),
                    committed: true,
                },
                cx,
            )
        }))
}

pub(super) fn share(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(track) = app.bridge.state.sharing.clone() else {
        return column();
    };
    if crate::ui::mobile_layout() {
        return share_sheet(app, track, window, cx);
    }
    let url = share_link(&track);
    let copied = app.bridge.state.copied;
    let playing = app.bridge.state.player.playing
        && app
            .bridge
            .state
            .current()
            .is_some_and(|current| current.id == track.id);
    let image = app.cover(track.artwork_url.as_deref());
    column()
        .child(title(text("desktop-share")))
        .child(
            row().child(cover(image, px(100.0))).child(
                column()
                    .child(track.title)
                    .child(detail(track.artist))
                    .child(button(
                        "share-card",
                        text(if playing {
                            "common-pause"
                        } else {
                            "common-play"
                        }),
                        cx,
                    )),
            ),
        )
        .child(detail(text("desktop-share-detail")))
        .child(detail(url))
        .child(
            actions()
                .child(button("share-close", text("common-close"), cx))
                .child(primary_button(
                    "share-copy",
                    text(if copied {
                        "common-link-copied"
                    } else {
                        "desktop-copy-link"
                    }),
                    cx,
                )),
        )
}

/// The phone's share sheet: the card being sent, the song or the lines being sung, and
/// the two ways out of the app with it.
fn share_sheet(
    app: &mut SurcoApp,
    track: surco_core::Track,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let state = &app.bridge.state;
    let lines = state.share_lines();
    let lyrics = state.share_lyrics && !lines.is_empty();
    // The first line on the card is the one being sung, and it fills as it is sung.
    let mut sung = None;
    if lyrics
        && state
            .current()
            .is_some_and(|current| current.id == track.id)
    {
        let playhead = state.playhead_ms(std::time::Instant::now());
        let synced = state.lines();
        let motion = state.motion && !state.settings.reduce_motion;
        sung = surco_core::lyrics::active(synced, playhead)
            .and_then(|index| synced.get(index))
            .filter(|line| !line.is_gap())
            .map(|line| {
                crate::ui::lyrics::line_content(line, playhead, 20., true, motion, 0., 1., window)
            });
    }
    let has_lines = !lines.is_empty();
    let copied = state.copied;
    let tint = track
        .artwork_url
        .as_deref()
        .and_then(|url| state.tints.get(url))
        .copied();
    let image = app.cover(track.artwork_url.as_deref());
    let art = |size: f32, radius: f32| {
        div()
            .size(px(size))
            .flex_shrink_0()
            .rounded(px(radius))
            .bg(rgb(BG_ELEVATED))
            .children(image.clone().map(|image| {
                img(image)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(px(radius))
            }))
    };
    let names = |size: f32| {
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .text_size(px(size))
                    .font_weight(FontWeight::BOLD)
                    .line_clamp(2)
                    .child(track.title.clone()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgba(0xFFFFFFB3))
                    .truncate()
                    .child(track.artist.clone()),
            )
    };
    let body = if lyrics {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(art(40., 4.))
                    .child(names(14.)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(lines.into_iter().enumerate().map(|(index, line)| {
                        let line = match (index, sung.take()) {
                            (0, Some(filled)) => filled,
                            _ => line.into_any_element(),
                        };
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .line_height(px(26.))
                            .child(line)
                    })),
            )
    } else {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .text_center()
            .child(art(180., 8.))
            .child(names(18.).items_center())
    };
    let card = div()
        .w(px(272.))
        .p_5()
        .rounded(px(16.))
        .bg(rgb(crate::ui::mobile::shade(tint, 2)))
        .flex()
        .flex_col()
        .gap_4()
        .child(body)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xFFFFFFB3))
                .child("Surco"),
        );
    let chip = |id: &'static str, label: &'static str, on: bool, cx: &mut Cx<'_>| {
        div()
            .id(id)
            .h(px(32.))
            .px_3()
            .flex()
            .items_center()
            .rounded_full()
            .text_sm()
            .cursor_pointer()
            .map(|d| {
                if on {
                    d.bg(rgb(TEXT_PRIMARY)).text_color(rgb(BG_SURFACE))
                } else {
                    d.border_1().border_color(rgba(0xFFFFFF47))
                }
            })
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: id.into() }, cx)
            }))
            .child(text(label))
    };
    let out = |id: &'static str, icon: &'static str, label: &'static str, cx: &mut Cx<'_>| {
        div()
            .id(id)
            .w(px(88.))
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: id.into() }, cx)
            }))
            .child(
                div()
                    .size(px(52.))
                    .rounded_full()
                    .bg(rgb(BG_ELEVATED))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph(icon, 22., TEXT_PRIMARY)),
            )
            .child(div().text_xs().text_center().child(text(label)))
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_5()
        .child(card)
        .when(has_lines, |d| {
            d.child(
                div()
                    .flex()
                    .gap_2()
                    .child(chip("share-tab:song", "mobile-share-song", !lyrics, cx))
                    .child(chip("share-tab:lyrics", "mobile-share-lyrics", lyrics, cx)),
            )
        })
        .child(
            div()
                .flex()
                .justify_center()
                .gap_4()
                .child(out(
                    "share-copy",
                    "copy",
                    if copied {
                        "common-link-copied"
                    } else {
                        "desktop-copy-link"
                    },
                    cx,
                ))
                .child(out("share-system", "share-2", "desktop-share", cx)),
        )
}

pub(super) fn confirm(state: &State, cx: &mut Cx<'_>) -> Div {
    let (message, description) = match state.confirm {
        Some(Confirm::DeletePlaylist(id)) => {
            let name = state
                .collection
                .playlist(id)
                .map_or(text("desktop-this-playlist"), |list| list.name.as_str());
            (
                localized!("desktop-delete-playlist-title", name = name),
                "desktop-delete-playlist-detail",
            )
        }
        Some(Confirm::ClearDownloads) => (
            text("desktop-clear-downloads-title").to_owned(),
            "desktop-clear-downloads-detail",
        ),
        Some(Confirm::ClearRecent) => (
            text("desktop-clear-recent-title").to_owned(),
            "desktop-clear-recent-detail",
        ),
        Some(Confirm::ClearQueue) => (
            text("desktop-clear-queue-title").to_owned(),
            "desktop-clear-queue-detail",
        ),
        None => return column(),
    };
    column()
        .child(title(message))
        .child(detail(text(description)))
        .child(
            actions()
                .child(button("confirm-cancel", text("common-cancel"), cx))
                .child(
                    Button::new("confirm-yes")
                        .danger()
                        .small()
                        .label(text("desktop-confirm"))
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.dispatch(
                                UiAction::Clicked {
                                    id: "confirm-yes".into(),
                                },
                                cx,
                            )
                        })),
                ),
        )
}
