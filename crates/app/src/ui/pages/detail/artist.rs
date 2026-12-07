use std::sync::Arc;

use gpui_kit::{prelude::*, *};
use surco_core::{AlbumRef, Artist, ArtistRef, Track};
use surco_engine::{
    i18n,
    state::{Discography, State, DISCOGRAPHY_PREVIEW},
    UiAction,
};

use crate::{
    host::SurcoApp,
    icons::glyph,
    theme::{encore, BG_CONTROL, BG_ELEVATED, BG_HOVER, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY},
    ui::text,
};

use super::super::{
    media_card,
    section::{discography_title, preview_heading},
    section_heading,
};

pub(super) const POPULAR_COLLAPSED: usize = 5;
/// How many music videos and related artists each shelf shows.
const SHELF_LIMIT: usize = 6;

pub(super) fn popular_visible_count(total: usize, expanded: bool) -> usize {
    if expanded {
        total
    } else {
        total.min(POPULAR_COLLAPSED)
    }
}

pub(super) fn play_action(playing_here: bool) -> &'static str {
    if playing_here {
        "play-pause"
    } else {
        "page-play"
    }
}

fn biography(state: &State) -> Option<&str> {
    state
        .artist_page_description()
        .filter(|description| !description.trim().is_empty())
}

fn fan_releases<'a>(
    state: &'a State,
    artist_id: &'a str,
) -> impl Iterator<Item = (String, &'a AlbumRef)> {
    state
        .fans_of
        .iter()
        .enumerate()
        .filter(move |(_, (seed, _))| seed.id == artist_id)
        .flat_map(|(shelf, (_, albums))| {
            albums
                .iter()
                .enumerate()
                .map(move |(index, album)| (format!("fans-{shelf}-album:{index}"), album))
        })
}

pub(super) fn discography(
    artist: &Artist,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    if artist.albums.is_empty() && artist.singles.is_empty() {
        return None;
    }
    let active = app.bridge.state.discography_filter(&artist.id);
    let (popular, singles) = match i18n::current() {
        i18n::Language::English => ("Popular releases", "Singles"),
        i18n::Language::Spanish => ("Lanzamientos populares", "Sencillos"),
    };
    let releases: Vec<_> = active.releases(artist).collect();
    let section_key = format!("discography:{}", artist.id);
    let header_row = preview_heading(
        discography_title(),
        (releases.len() > DISCOGRAPHY_PREVIEW).then_some(section_key.as_str()),
        app,
        cx,
    );
    let filters = div().flex().flex_wrap().gap_2().children(
        [
            (Discography::Popular, "discography-filter:popular", popular),
            (
                Discography::Albums,
                "discography-filter:albums",
                text("common-albums"),
            ),
            (Discography::Singles, "discography-filter:singles", singles),
        ]
        .into_iter()
        .map(|(filter, id, label)| {
            let selected = active == filter;
            div()
                .id(id)
                .h(px(32.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .bg(rgb(if selected { TEXT_PRIMARY } else { BG_CONTROL }))
                .text_color(rgb(if selected {
                    encore::BACKGROUND_PRESS
                } else {
                    TEXT_PRIMARY
                }))
                .hover(move |style| style.bg(rgb(if selected { 0xEAEAEA } else { BG_HOVER })))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: id.into() }, cx);
                }))
                .child(label)
        }),
    );
    let shelf = if releases.is_empty() {
        div()
            .py_4()
            .text_sm()
            .text_color(rgb(TEXT_SECONDARY))
            .child(text("desktop-nothing-yet"))
            .into_any_element()
    } else {
        div()
            .id(SharedString::from(format!(
                "artist-discog-strip:{}",
                artist.id
            )))
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .flex()
            .flex_nowrap()
            .gap_3()
            .children(
                releases
                    .into_iter()
                    .take(DISCOGRAPHY_PREVIEW)
                    .map(|(action, album)| {
                        let subtitle = if album.year.is_empty() {
                            album.artist.clone().unwrap_or_default()
                        } else {
                            album.year.clone()
                        };
                        media_card(
                            action,
                            album.title.clone(),
                            subtitle,
                            album.artwork_url.as_deref(),
                            false,
                            app,
                            cx,
                        )
                    }),
            )
            .into_any_element()
    };
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(header_row)
            .child(filters)
            .child(shelf),
    )
}

pub(super) fn about_card(
    state: &State,
    artist_id: &str,
    subscribers: Option<&str>,
    art: Option<Arc<Image>>,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    let description = biography(state)?.to_owned();
    let expanded_state = window.use_keyed_state(
        SharedString::from(format!("artist-about-expanded:{artist_id}")),
        cx,
        |_, _| false,
    );
    let expanded = *expanded_state.read(cx);
    let preview = if expanded {
        description.clone()
    } else {
        match description.char_indices().nth(260) {
            Some((end, _)) => format!(
                "{}…",
                description[..end]
                    .rsplit_once(char::is_whitespace)
                    .map_or(&description[..end], |(kept, _)| kept)
            ),
            None => description.clone(),
        }
    };
    let toggle = expanded_state.clone();
    let subscribers_line = subscribers
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_heading(text("desktop-about")))
            .child(
                div()
                    .id(SharedString::from(format!("artist-about-card:{artist_id}")))
                    .relative()
                    .w_full()
                    .max_w(px(760.))
                    .min_h(px(340.))
                    .overflow_hidden()
                    .rounded(px(encore::RADIUS_XL))
                    .bg(rgb(BG_ELEVATED))
                    .cursor_pointer()
                    .flex()
                    .items_end()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        toggle.update(cx, |open, _| *open = !*open);
                        cx.notify();
                    }))
                    .when_some(art, |card, art| {
                        card.child(
                            img(art)
                                .absolute()
                                .inset_0()
                                .size_full()
                                .rounded(px(encore::RADIUS_XL))
                                .object_fit(ObjectFit::Cover),
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded_b(px(encore::RADIUS_XL))
                                .bg(linear_gradient(
                                    180.,
                                    linear_color_stop(rgba(0x00000000), 0.35),
                                    linear_color_stop(rgba(0x000000D9), 1.),
                                )),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .min_w_0()
                            .p_6()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .text_color(rgb(TEXT_PRIMARY))
                            .when_some(subscribers_line, |d, sub| {
                                d.child(div().text_base().font_weight(FontWeight::BOLD).child(sub))
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .line_height(px(21.))
                                    .line_clamp(3)
                                    .text_color(rgba(0xFFFFFFE6))
                                    .child(preview),
                            ),
                    ),
            ),
    )
}

pub(super) fn fans_shelf(
    artist: &Artist,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    let releases: Vec<_> = fan_releases(&app.bridge.state, &artist.id)
        .map(|(action, album)| (action, album.clone()))
        .collect();
    if releases.is_empty() {
        return None;
    }
    let shelf = release_shelf(releases.into_iter(), app, cx);
    let heading = format!("{} {}", text("desktop-for-fans-of"), artist.name);
    Some(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_heading(heading))
            .child(shelf),
    )
}

fn release_shelf(
    releases: impl Iterator<Item = (String, impl std::borrow::Borrow<AlbumRef>)>,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .children(releases.map(|(action, album)| {
            let album = album.borrow();
            let subtitle = if album.year.is_empty() {
                album.artist.clone().unwrap_or_default()
            } else {
                album.year.clone()
            };
            media_card(
                action,
                album.title.clone(),
                subtitle,
                album.artwork_url.as_deref(),
                false,
                app,
                cx,
            )
        }))
}

fn videos_title() -> &'static str {
    match i18n::current() {
        i18n::Language::English => "Music videos",
        i18n::Language::Spanish => "Videos musicales",
    }
}

fn related_title() -> &'static str {
    match i18n::current() {
        i18n::Language::English => "Fans also like",
        i18n::Language::Spanish => "A los fans también les gusta",
    }
}

fn artist_label() -> &'static str {
    match i18n::current() {
        i18n::Language::English => "Artist",
        i18n::Language::Spanish => "Artista",
    }
}

pub(super) fn videos_shelf(
    artist: &Artist,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    if artist.videos.is_empty() {
        return None;
    }
    let cards: Vec<_> = artist
        .videos
        .iter()
        .take(SHELF_LIMIT)
        .enumerate()
        .map(|(index, video)| video_card(format!("artist-video:{index}"), video, app, cx))
        .collect();
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(section_heading(videos_title()))
            .child(card_strip(&artist.id, "videos", cards)),
    )
}

pub(super) fn related_shelf(
    artist: &Artist,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    if artist.related.is_empty() {
        return None;
    }
    let cards: Vec<_> = artist
        .related
        .iter()
        .take(SHELF_LIMIT)
        .enumerate()
        .map(|(index, related)| artist_card(format!("artist-related:{index}"), related, app, cx))
        .collect();
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(section_heading(related_title()))
            .child(card_strip(&artist.id, "related", cards)),
    )
}

fn card_strip(artist_id: &str, kind: &str, cards: Vec<Stateful<Div>>) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!(
            "artist-{kind}-strip:{artist_id}"
        )))
        .w_full()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .flex()
        .flex_nowrap()
        .gap_3()
        .children(cards)
}

/// A 16:9 frame; the rounding sits on the image, since GPUI does not clip children.
fn video_card(
    action: String,
    video: &Track,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let thumb = match app.cover(video.artwork_url.as_deref()) {
        Some(image) => img(image)
            .w_full()
            .h(px(158.))
            .rounded(px(8.))
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .w_full()
            .h(px(158.))
            .rounded(px(8.))
            .bg(rgb(BG_ELEVATED))
            .flex()
            .items_center()
            .justify_center()
            .child(glyph("music", 40., TEXT_MUTED))
            .into_any_element(),
    };
    let click = action.clone();
    div()
        .id(SharedString::from(action))
        .w(px(280.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap_2()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: click.clone() }, cx);
        }))
        .child(thumb)
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(TEXT_PRIMARY))
                .truncate()
                .child(video.title.clone()),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .truncate()
                .child(video.artist.clone()),
        )
}

/// A circular portrait with the name and what it is.
fn artist_card(
    action: String,
    related: &ArtistRef,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let portrait = match app.cover(related.artwork_url.as_deref()) {
        Some(image) => img(image)
            .size(px(156.))
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(px(156.))
            .rounded_full()
            .bg(rgb(BG_ELEVATED))
            .flex()
            .items_center()
            .justify_center()
            .child(glyph("profile", 40., TEXT_MUTED))
            .into_any_element(),
    };
    let click = action.clone();
    div()
        .id(SharedString::from(action))
        .w(px(176.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap_2()
        .p_2p5()
        .rounded(px(encore::RADIUS_LG))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: click.clone() }, cx);
        }))
        .child(portrait)
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(TEXT_PRIMARY))
                .truncate()
                .child(related.name.clone()),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .child(artist_label()),
        )
}

#[cfg(test)]
mod tests {
    use surco_core::{AlbumRef, Artist, ArtistRef, Track};
    use surco_engine::{
        backend::{Command, Target},
        state::{Page, State},
        UiAction,
    };

    use super::{biography, fan_releases, play_action, popular_visible_count, Discography};

    #[test]
    fn popular_song_limit_shows_top_five_until_expanded() {
        assert_eq!(popular_visible_count(3, false), 3);
        assert_eq!(popular_visible_count(10, false), 5);
        assert_eq!(popular_visible_count(10, true), 10);
    }

    fn artist_ref(id: &str) -> ArtistRef {
        ArtistRef {
            id: id.into(),
            name: "Artist".into(),
            subscribers: None,
            artwork_url: None,
        }
    }

    fn release(id: &str) -> AlbumRef {
        AlbumRef {
            id: id.into(),
            title: id.into(),
            artist: None,
            year: String::new(),
            artwork_url: None,
        }
    }

    fn artist() -> Artist {
        Artist {
            id: "artist".into(),
            name: "Artist".into(),
            subscribers: None,
            artwork_url: None,
            albums: vec![release("album-1"), release("album-2")],
            singles: vec![release("single-1"), release("single-2")],
            videos: Vec::new(),
            related: Vec::new(),
            songs: vec![Track {
                id: "song".into(),
                title: "Song".into(),
                artist: "Artist".into(),
                artist_id: Some("artist".into()),
                album: None,
                album_id: None,
                artwork_url: None,
                duration_ms: 0,
                explicit: false,
            }],
        }
    }

    fn click(state: &mut State, id: &str) -> Vec<Command> {
        state.update(&UiAction::Clicked { id: id.into() })
    }

    #[test]
    fn discography_filters_catalog_shelves_and_opens_the_original_release() {
        let mut artist = artist();
        for (filter, expected) in [
            (
                Discography::default(),
                &[
                    ("page-album:0", "album-1"),
                    ("page-album:1", "album-2"),
                    ("page-single:0", "single-1"),
                    ("page-single:1", "single-2"),
                ][..],
            ),
            (
                Discography::Albums,
                &[("page-album:0", "album-1"), ("page-album:1", "album-2")],
            ),
            (
                Discography::Singles,
                &[("page-single:0", "single-1"), ("page-single:1", "single-2")],
            ),
        ] {
            let actual = filter.releases(&artist).collect::<Vec<_>>();
            assert_eq!(
                actual
                    .iter()
                    .map(|(action, release)| (action.as_str(), release.id.as_str()))
                    .collect::<Vec<_>>(),
                expected
            );
            for (action, release) in actual {
                let mut state = State::default();
                state.page = Page::Artist(artist.clone());
                let target = Target::Album(release.id.clone());
                assert_eq!(
                    click(&mut state, &action),
                    vec![Command::Open(target.clone())]
                );
                assert!(matches!(state.page, Page::Loading(next) if next == target));
            }
        }
        artist.albums.clear();
        assert_eq!(Discography::Albums.releases(&artist).count(), 0);
        assert_eq!(Discography::Popular.releases(&artist).count(), 2);
        artist.singles.clear();
        assert_eq!(Discography::Popular.releases(&artist).count(), 0);
    }

    #[test]
    fn artist_play_button_pauses_its_active_list_and_otherwise_starts_it() {
        let artist = artist();
        let mut state = State::default();
        state.page = Page::Artist(artist.clone());
        assert_eq!(
            click(&mut state, play_action(false)),
            vec![
                Command::PlayList {
                    tracks: artist.songs,
                    index: 0
                },
                Command::ArtistPageAbout(artist.id),
            ]
        );
        assert_eq!(
            click(&mut state, play_action(true)),
            vec![Command::PlayPause]
        );
    }

    #[test]
    fn biography_requires_a_nonblank_catalog_description_for_this_artist() {
        use surco_engine::backend::{Content, Event};

        let mut state = State::default();
        let target = Target::Artist("artist".into());
        state.page = Page::Song(artist().songs.remove(0));
        assert_eq!(
            click(&mut state, "do:artist:page-track:0"),
            vec![Command::Open(target.clone())]
        );
        assert!(state
            .apply(Event::Opened {
                target,
                result: Ok(Content::Artist(artist()))
            })
            .contains(&Command::ArtistPageAbout("artist".into())));
        assert_eq!(biography(&state), None);
        state.about = Some((
            "Artist".into(),
            Some((artist_ref("artist"), Some("Playback bio".into()))),
        ));
        assert_eq!(
            biography(&state),
            None,
            "even the same artist's playback bio is separate"
        );
        state.apply(Event::ArtistPageAbout {
            id: "artist".into(),
            description: Some("Catalog biography\nSecond line.".into()),
        });
        assert_eq!(biography(&state), Some("Catalog biography\nSecond line."));
        click(&mut state, "liked");
        assert_eq!(biography(&state), None);
        click(&mut state, "back");
        assert_eq!(biography(&state), Some("Catalog biography\nSecond line."));

        let mut other = artist();
        other.id = "other".into();
        let target = Target::Artist(other.id.clone());
        state.page = Page::Loading(target.clone());
        assert!(state
            .apply(Event::Opened {
                target,
                result: Ok(Content::Artist(other))
            })
            .contains(&Command::ArtistPageAbout("other".into())));
        assert_eq!(biography(&state), None, "same name is not the same artist");
        state.apply(Event::ArtistPageAbout {
            id: "other".into(),
            description: Some(" \n ".into()),
        });
        assert_eq!(biography(&state), None);
    }

    #[test]
    fn fan_recommendations_require_a_matching_seed_and_open_the_original_album() {
        let mut state = State::default();
        state.page = Page::Artist(artist());
        state.fans_of = vec![(artist_ref("other"), vec![release("different")])];
        assert_eq!(fan_releases(&state, "artist").count(), 0);
        state.fans_of.push((artist_ref("artist"), vec![]));
        assert_eq!(fan_releases(&state, "artist").count(), 0);
        state.fans_of[1].1.push(release("recommended"));
        let releases = fan_releases(&state, "artist").collect::<Vec<_>>();
        assert_eq!(
            releases,
            vec![("fans-1-album:0".into(), &release("recommended"))]
        );
        let action = releases[0].0.clone();
        let target = Target::Album("recommended".into());
        assert_eq!(
            click(&mut state, &action),
            vec![Command::Open(target.clone())]
        );
        assert!(matches!(state.page, Page::Loading(next) if next == target));
    }
}
