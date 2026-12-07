use std::time::Duration;

use gpui_kit::{component::scroll::ScrollableElement, prelude::*, *};
use surco_engine::{
    state::{Entry, Searched},
    UiAction,
};

use crate::{
    host::SurcoApp,
    icons::{glyph, with_tooltip},
    theme::{encore, TEXT_PRIMARY, TEXT_SECONDARY},
};

use super::text;

const CLEAR_ID: &str = "recent-search-clear";

#[derive(Debug, PartialEq)]
struct RecentRow<'a> {
    index: usize,
    title: &'a str,
    subtitle: Option<String>,
    artwork: Option<&'a str>,
    playable: bool,
}

impl RecentRow<'_> {
    fn open_id(&self) -> String {
        format!("recent-search:{}", self.index)
    }

    fn remove_id(&self) -> String {
        format!("recent-search-remove:{}", self.index)
    }
}

fn visible_rows<'a>(focused: bool, query: &str, history: &'a [Searched]) -> Vec<RecentRow<'a>> {
    if !focused || !query.is_empty() {
        return Vec::new();
    }

    fn subtitle(kind: &str, creator: Option<&str>) -> String {
        let kind = text(kind);
        match creator.filter(|creator| !creator.is_empty()) {
            Some(creator) => format!("{kind} • {creator}"),
            None => kind.to_owned(),
        }
    }

    history
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let (title, subtitle, artwork, playable) = match item {
                Searched::Query(query) => (query.as_str(), None, None, false),
                Searched::Track { track } => (
                    track.title.as_str(),
                    Some(subtitle("common-song", Some(&track.artist))),
                    track.artwork_url.as_deref(),
                    true,
                ),
                Searched::Entry(entry) => (
                    entry.title(),
                    Some(match entry {
                        Entry::Album(album) => subtitle("common-album", album.artist.as_deref()),
                        Entry::Artist(_) => subtitle("common-artist", None),
                    }),
                    entry.artwork().as_deref(),
                    false,
                ),
            };
            RecentRow {
                index,
                title,
                subtitle,
                artwork,
                playable,
            }
        })
        .collect()
}

pub(super) fn render(
    app: &mut SurcoApp,
    focused: bool,
    max_height: Pixels,
    cx: &mut Context<SurcoApp>,
) -> Option<AnyElement> {
    let state = &app.bridge.state;
    let rows = visible_rows(focused, &state.query, &state.collection.searches);
    if rows.is_empty() {
        return None;
    }
    let reduce_motion = state.settings.reduce_motion;
    // Borrow the history only while preparing row data; artwork decoding uses the host cache.
    let rows: Vec<_> = rows.into_iter().map(|row| {
        let open = row.open_id();
        let remove = row.remove_id();
        let circular = matches!(state.collection.searches.get(row.index), Some(Searched::Entry(Entry::Artist(_))));
        let sounding = state.player.playing && matches!(state.collection.searches.get(row.index),
            Some(Searched::Track { track }) if state.current().is_some_and(|current| current.id == track.id));
        (open, remove, row.title.to_owned(), row.subtitle, row.artwork.map(str::to_owned), row.playable, circular, sounding)
    }).collect();

    let list = div()
        .id("recent-search-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .children(rows.into_iter().map(
            |(open, remove, title, subtitle, artwork, playable, circular, sounding)| {
                let group = SharedString::from(open.clone());
                let image = app.cover(artwork.as_deref());
                // GPUI does not clip children to rounded corners, so the image is rounded itself.
                let radius = if circular { px(24.) } else { px(4.) };
                let tile = div()
                    .relative()
                    .size(px(48.))
                    .flex_shrink_0()
                    .rounded(radius)
                    .overflow_hidden()
                    .bg(rgb(0x383838))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(match image {
                        Some(image) => img(image)
                            .size_full()
                            .rounded(radius)
                            .object_fit(ObjectFit::Cover)
                            .into_any_element(),
                        None => glyph(
                            if subtitle.is_none() {
                                "search"
                            } else {
                                "music"
                            },
                            20.,
                            TEXT_SECONDARY,
                        )
                        .into_any_element(),
                    });
                let tile = if playable {
                    // The cover plays or pauses the song in place, and the searches stay open.
                    let toggle = open.clone();
                    tile.id(SharedString::from(format!("{open}:toggle")))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.dispatch(UiAction::Clicked { id: toggle.clone() }, cx);
                        }))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgba(0x00000080))
                                .opacity(0.)
                                .group_hover(group.clone(), |s| s.opacity(1.))
                                .child(glyph(
                                    if sounding { "pause" } else { "play" },
                                    20.,
                                    TEXT_PRIMARY,
                                )),
                        )
                        .into_any_element()
                } else {
                    tile.into_any_element()
                };

                div()
                    .group(group.clone())
                    .rounded(px(4.))
                    .hover(|s| s.bg(rgba(0xFFFFFF1A)))
                    .flex()
                    .items_center()
                    .pr_1()
                    .child(
                        div()
                            .id(SharedString::from(open.clone()))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_3()
                            .p_2()
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, window, cx| {
                                window.blur(cx);
                                app.dispatch(UiAction::Clicked { id: open.clone() }, cx);
                            }))
                            .child(tile)
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_base()
                                            .text_color(rgb(TEXT_PRIMARY))
                                            .truncate()
                                            .child(title),
                                    )
                                    .when_some(subtitle, |d, subtitle| {
                                        d.child(
                                            div()
                                                .text_sm()
                                                .text_color(rgb(TEXT_SECONDARY))
                                                .truncate()
                                                .child(subtitle),
                                        )
                                    }),
                            ),
                    )
                    .child(with_tooltip(
                        div()
                            .id(SharedString::from(remove.clone()))
                            .size(px(32.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .opacity(0.)
                            .group_hover(group, |s| s.opacity(1.))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: remove.clone() }, cx);
                            }))
                            .child(glyph("close", 16., TEXT_PRIMARY)),
                        text("common-remove"),
                    ))
            },
        ));

    // Spotify `.HrbnNN7vkqezs06y4T6p`: elevated `#2A2A2A`, radius 8, padding 8, two shadows.
    let panel = div()
        .id("recent-search-dropdown")
        .occlude()
        .flex()
        .flex_col()
        .max_h(max_height)
        .rounded(px(8.))
        .bg(rgb(encore::BACKGROUND_ELEVATED_HIGHLIGHT))
        .shadow(vec![
            BoxShadow {
                color: rgba(0x0000004D).into(),
                offset: point(px(0.), px(16.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            },
            BoxShadow {
                color: rgba(0x00000033).into(),
                offset: point(px(0.), px(6.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            },
        ])
        .p_2()
        .child(
            div()
                .pt_2()
                .pb_1()
                .px_2()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .min_w_0()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(text("desktop-recent-searches")),
                )
                .child(
                    div()
                        .id(CLEAR_ID)
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT_SECONDARY))
                        .hover(|s| s.text_color(rgb(TEXT_PRIMARY)).underline())
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.dispatch(
                                UiAction::Clicked {
                                    id: CLEAR_ID.into(),
                                },
                                cx,
                            );
                        }))
                        .child(text("common-clear")),
                ),
        )
        .child(list);
    Some(if reduce_motion {
        panel.into_any_element()
    } else {
        panel
            .with_animation(
                "recent-search-fade",
                Animation::new(Duration::from_millis(220)).with_easing(ease_in_out),
                |panel, delta| panel.opacity(delta),
            )
            .into_any_element()
    })
}

#[cfg(test)]
mod tests;
