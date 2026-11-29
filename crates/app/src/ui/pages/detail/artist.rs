use std::sync::Arc;

use gpui_kit::{prelude::*, *};
use surco_core::{AlbumRef, Artist};
use surco_engine::{i18n, state::State};

use crate::{
    host::SurcoApp,
    theme::{encore, BG_CONTROL, BG_ELEVATED, BG_HOVER, TEXT_PRIMARY, TEXT_SECONDARY},
    ui::text,
};

use super::super::{media_card, section_heading};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Discography {
    #[default]
    Popular,
    Albums,
    Singles,
}

impl Discography {
    fn releases(self, artist: &Artist) -> impl Iterator<Item = (String, &AlbumRef)> {
        // The catalog exposes top albums and top singles, not a cross-format ranking.
        artist.albums.iter().enumerate()
            .filter(move |_| self != Self::Singles)
            .map(|(index, album)| (format!("page-album:{index}"), album))
            .chain(artist.singles.iter().enumerate()
                .filter(move |_| self != Self::Albums)
                .map(|(index, single)| (format!("page-single:{index}"), single)))
    }
}

pub(super) const POPULAR_COLLAPSED: usize = 5;

pub(super) fn popular_visible_count(total: usize, expanded: bool) -> usize {
    if expanded {
        total
    } else {
        total.min(POPULAR_COLLAPSED)
    }
}

pub(super) fn play_action(playing_here: bool) -> &'static str {
    if playing_here { "play-pause" } else { "page-play" }
}

fn biography(state: &State) -> Option<&str> {
    state.artist_page_description().filter(|description| !description.trim().is_empty())
}

fn fan_releases<'a>(state: &'a State, artist_id: &'a str) -> impl Iterator<Item = (String, &'a AlbumRef)> {
    state.fans_of.iter().enumerate()
        .filter(move |(_, (seed, _))| seed.id == artist_id)
        .flat_map(|(shelf, (_, albums))| albums.iter().enumerate()
            .map(move |(index, album)| (format!("fans-{shelf}-album:{index}"), album)))
}

pub(super) fn discography(
    artist: &Artist,
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    if artist.albums.is_empty() && artist.singles.is_empty() {
        return None;
    }
    let state = window.use_keyed_state(
        SharedString::from(format!("artist-discography:{}", artist.id)),
        cx,
        |_, _| Discography::default(),
    );
    let show_all_state = window.use_keyed_state(
        SharedString::from(format!("artist-discography-all:{}", artist.id)),
        cx,
        |_, _| false,
    );
    let active = *state.read(cx);
    let show_all = *show_all_state.read(cx);
    let (heading, popular, singles, show_all_label) = match i18n::current() {
        i18n::Language::English => (
            "Discography",
            "Popular releases",
            "Singles",
            if show_all { "Show less" } else { "Show all" },
        ),
        i18n::Language::Spanish => (
            "Discografía",
            "Lanzamientos populares",
            "Sencillos",
            if show_all { "Mostrar menos" } else { "Mostrar todo" },
        ),
    };
    let toggle_all = show_all_state.clone();
    let header_row = div()
        .flex()
        .items_center()
        .justify_between()
        .child(section_heading(heading))
        .child(
            div()
                .id("artist-discography-show-all")
                .cursor_pointer()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_SECONDARY))
                .hover(|s| s.underline().text_color(rgb(TEXT_PRIMARY)))
                .on_click(cx.listener(move |_, _, _, cx| {
                    toggle_all.update(cx, |open, _| *open = !*open);
                    cx.notify();
                }))
                .child(show_all_label),
        );
    let filters = div().flex().flex_wrap().gap_2().children([
        (Discography::Popular, "artist-filter-popular", popular),
        (Discography::Albums, "artist-filter-albums", text("common-albums")),
        (Discography::Singles, "artist-filter-singles", singles),
    ].into_iter().map(|(filter, id, label)| {
        let state = state.clone();
        let selected = active == filter;
        div()
            .id(id)
            .px_3p5()
            .py_1p5()
            .rounded_full()
            .cursor_pointer()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .bg(rgb(if selected { TEXT_PRIMARY } else { BG_CONTROL }))
            .text_color(rgb(if selected { encore::BACKGROUND_PRESS } else { TEXT_PRIMARY }))
            .hover(move |style| style.bg(rgb(if selected { 0xEAEAEA } else { BG_HOVER })))
            .on_click(cx.listener(move |_, _, _, cx| {
                state.update(cx, |active, _| *active = filter);
                cx.notify();
            }))
            .child(label)
    }));
    let releases: Vec<_> = active.releases(artist).map(|(a, r)| (a, r.clone())).collect();
    let shelf = if releases.is_empty() {
        div()
            .py_4()
            .text_sm()
            .text_color(rgb(TEXT_SECONDARY))
            .child(text("desktop-nothing-yet"))
            .into_any_element()
    } else if show_all {
        release_shelf(releases.into_iter(), app, cx).into_any_element()
    } else {
        div()
            .id(SharedString::from(format!("artist-discog-strip:{}", artist.id)))
            .w_full()
            .overflow_x_scroll()
            .flex()
            .flex_nowrap()
            .gap_3()
            .children(releases.into_iter().map(|(action, album)| {
                let subtitle = if album.year.is_empty() {
                    album.artist.clone().unwrap_or_default()
                } else {
                    album.year.clone()
                };
                media_card(action, album.title, subtitle, album.artwork_url.as_deref(), false, app, cx)
            }))
            .into_any_element()
    };
    Some(div().flex().flex_col().gap_3().child(header_row).child(filters).child(shelf))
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
                                .object_fit(ObjectFit::Cover),
                        )
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(260.))
                                .bg(linear_gradient(
                                    180.,
                                    linear_color_stop(rgba(0x00000000), 0.),
                                    linear_color_stop(rgba(0x000000EC), 1.),
                                )),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .p_6()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .text_color(rgb(TEXT_PRIMARY))
                            .when_some(subscribers_line, |d, sub| {
                                d.child(div().text_base().font_weight(FontWeight::BOLD).child(sub))
                            })
                            .child(div().text_sm().line_height(px(21.)).text_color(rgba(0xFFFFFFE6)).child(preview)),
                    ),
            ),
    )
}

pub(super) fn fans_shelf(artist: &Artist, app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Option<Div> {
    let releases: Vec<_> = fan_releases(&app.bridge.state, &artist.id)
        .map(|(action, album)| (action, album.clone()))
        .collect();
    if releases.is_empty() {
        return None;
    }
    let shelf = release_shelf(releases.into_iter(), app, cx);
    let heading = format!("{} {}", text("desktop-for-fans-of"), artist.name);
    Some(div().flex().flex_col().gap_3().child(section_heading(heading)).child(shelf))
}

fn release_shelf(
    releases: impl Iterator<Item = (String, impl std::borrow::Borrow<AlbumRef>)>,
    app: &mut SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Div {
    div().flex().flex_wrap().gap_3().children(releases.map(|(action, album)| {
        let album = album.borrow();
        let subtitle = if album.year.is_empty() {
            album.artist.clone().unwrap_or_default()
        } else {
            album.year.clone()
        };
        media_card(action, album.title.clone(), subtitle, album.artwork_url.as_deref(), false, app, cx)
    }))
}

#[cfg(test)]
mod tests {
    use surco_core::{AlbumRef, Artist, ArtistRef, Track};
    use surco_engine::{backend::{Command, Target}, state::{Page, State}, UiAction};

    use super::{biography, fan_releases, play_action, popular_visible_count, Discography};

    #[test]
    fn popular_song_limit_shows_top_five_until_expanded() {
        assert_eq!(popular_visible_count(3, false), 3);
        assert_eq!(popular_visible_count(10, false), 5);
        assert_eq!(popular_visible_count(10, true), 10);
    }

    fn artist_ref(id: &str) -> ArtistRef {
        ArtistRef { id: id.into(), name: "Artist".into(), subscribers: None, artwork_url: None }
    }

    fn release(id: &str) -> AlbumRef {
        AlbumRef { id: id.into(), title: id.into(), artist: None, year: String::new(), artwork_url: None }
    }

    fn artist() -> Artist {
        Artist {
            id: "artist".into(),
            name: "Artist".into(),
            subscribers: None,
            artwork_url: None,
            albums: vec![release("album-1"), release("album-2")],
            singles: vec![release("single-1"), release("single-2")],
            songs: vec![Track {
                id: "song".into(),
                title: "Song".into(),
                artist: "Artist".into(),
                artist_id: Some("artist".into()),
                album: None,
                album_id: None,
                artwork_url: None,
                duration_ms: 0,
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
            (Discography::default(), &[
                ("page-album:0", "album-1"), ("page-album:1", "album-2"),
                ("page-single:0", "single-1"), ("page-single:1", "single-2"),
            ][..]),
            (Discography::Albums, &[("page-album:0", "album-1"), ("page-album:1", "album-2")]),
            (Discography::Singles, &[("page-single:0", "single-1"), ("page-single:1", "single-2")]),
        ] {
            let actual = filter.releases(&artist).collect::<Vec<_>>();
            assert_eq!(actual.iter().map(|(action, release)| (action.as_str(), release.id.as_str())).collect::<Vec<_>>(), expected);
            for (action, release) in actual {
                let mut state = State::default();
                state.page = Page::Artist(artist.clone());
                let target = Target::Album(release.id.clone());
                assert_eq!(click(&mut state, &action), vec![Command::Open(target.clone())]);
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
        assert_eq!(click(&mut state, play_action(false)), vec![
            Command::PlayList { tracks: artist.songs, index: 0 },
            Command::ArtistPageAbout(artist.id),
        ]);
        assert_eq!(click(&mut state, play_action(true)), vec![Command::PlayPause]);
    }

    #[test]
    fn biography_requires_a_nonblank_catalog_description_for_this_artist() {
        use surco_engine::backend::{Content, Event};

        let mut state = State::default();
        let target = Target::Artist("artist".into());
        state.page = Page::Song(artist().songs.remove(0));
        assert_eq!(click(&mut state, "do:artist:page-track:0"), vec![Command::Open(target.clone())]);
        assert!(state.apply(Event::Opened { target, result: Ok(Content::Artist(artist())) })
            .contains(&Command::ArtistPageAbout("artist".into())));
        assert_eq!(biography(&state), None);
        state.about = Some(("Artist".into(), Some((artist_ref("artist"), Some("Playback bio".into())))));
        assert_eq!(biography(&state), None, "even the same artist's playback bio is separate");
        state.apply(Event::ArtistPageAbout { id: "artist".into(), description: Some("Catalog biography\nSecond line.".into()) });
        assert_eq!(biography(&state), Some("Catalog biography\nSecond line."));
        click(&mut state, "liked");
        assert_eq!(biography(&state), None);
        click(&mut state, "back");
        assert_eq!(biography(&state), Some("Catalog biography\nSecond line."));

        let mut other = artist();
        other.id = "other".into();
        let target = Target::Artist(other.id.clone());
        state.page = Page::Loading(target.clone());
        assert!(state.apply(Event::Opened { target, result: Ok(Content::Artist(other)) })
            .contains(&Command::ArtistPageAbout("other".into())));
        assert_eq!(biography(&state), None, "same name is not the same artist");
        state.apply(Event::ArtistPageAbout { id: "other".into(), description: Some(" \n ".into()) });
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
        assert_eq!(releases, vec![("fans-1-album:0".into(), &release("recommended"))]);
        let action = releases[0].0.clone();
        let target = Target::Album("recommended".into());
        assert_eq!(click(&mut state, &action), vec![Command::Open(target.clone())]);
        assert!(matches!(state.page, Page::Loading(next) if next == target));
    }
}
