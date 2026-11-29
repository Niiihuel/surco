use gpui_kit::{prelude::*, *};
use surco_engine::state::{Page, State};

use crate::{host::SurcoApp, theme::{DISPLAY_FONT, TEXT_SECONDARY}};
use super::{button, pane, text};

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Context<SurcoApp>) -> impl IntoElement {
    let content = if matches!(app.bridge.state.page, Page::Lyrics) {
        super::lyrics::render(app, window, cx)
    } else if let Some(page) = super::modals::render_page(app, window, cx) {
        page
    } else if let Some(page) = super::pages::render_page(app, window, cx) {
        page
    } else {
        fallback_page(&app.bridge.state, cx)
    };
    pane().flex_1().min_w_0().child(div().id("center-stage").size_full().overflow_y_scroll().p_4().child(content))
}

fn fallback_page(state: &State, cx: &mut Context<SurcoApp>) -> Div {
    match &state.page {
        Page::Search if state.at_home() => home(state, cx),
        Page::Search => search(state, cx),
        Page::Downloads => tracks(state, text("common-downloads"), cx),
        Page::Liked => tracks(state, text("common-liked-songs"), cx),
        Page::Playlist(id) => tracks(state, state.collection.playlist(*id).map_or_else(|| text("common-playlist"), |list| list.name.as_str()), cx),
        Page::Loading(_) => heading("Loading…"),
        Page::Failed(_, error) => heading(error.clone()),
        Page::Artist(artist) => heading(artist.name.clone()),
        Page::Album(album) => heading(album.title.clone()),
        Page::Song(track) => heading(track.title.clone()),
        Page::Settings | Page::SettingsPart(_) => heading(text("common-settings")),
        Page::Profile => heading(text("desktop-profile")),
        Page::News => heading(text("desktop-news")),
        Page::Equalizer => heading(text("common-equalizer")),
        Page::Lyrics => heading(text("desktop-lyrics")),
        Page::Library => heading(text("common-library")),
        Page::Playing => heading(text("desktop-now-playing")),
        Page::Browse => heading(text("common-search")),
        Page::Patches => heading(text("common-patches")),
        Page::Mix(_) => heading(text("common-playlist")),
        Page::Replay => heading("Replay"),
        Page::Recognize => heading("Track recognition"),
        Page::Together => heading("Listening together"),
    }
}

fn heading(title: impl Into<SharedString>) -> Div {
    div().flex().flex_col().gap_2().child(div().text_xl().font_family(DISPLAY_FONT).child(title.into()))
}

fn home(state: &State, cx: &mut Context<SurcoApp>) -> Div {
    let name = state.profile.name.trim();
    let title = if name.is_empty() { text("common-onboarding-welcome").to_owned() } else { format!("{} · {name}", text("common-onboarding-welcome")) };
    heading(title)
        .child(div().text_color(rgb(TEXT_SECONDARY)).child(text("desktop-sort-recent")))
        .children(state.collection.recent.iter().take(8).enumerate()
            .map(|(index, entry)| button(format!("recent:{index}"), entry.title().to_owned(), cx)))
        .child(div().text_color(rgb(TEXT_SECONDARY)).child(text("common-recommended")))
        .children(state.recent_picks.iter().take(6).map(|track| div().child(track.title.clone())))
        .children(state.picked_artists.iter().take(3).map(|artist| div().child(artist.name.clone())))
        .children(state.picked_albums.iter().take(3).map(|album| div().child(album.title.clone())))
}

fn search(state: &State, cx: &mut Context<SurcoApp>) -> Div {
    let title = state.submitted.as_deref().unwrap_or_else(|| text("common-search"));
    let view = heading(title.to_owned());
    if state.searching {
        return view.child("Loading…");
    }
    if let Some(error) = &state.search_error {
        return view.child(error.clone());
    }
    let results = &state.found;
    if results.tracks.is_empty() && results.artists.is_empty() && results.albums.is_empty() {
        return view.child(text("common-no-results"));
    }
    view.children(results.tracks.iter().take(20).enumerate().map(|(index, track)| {
        button(format!("track:{index}"), track_label(track), cx)
    }))
    .children(results.artists.iter().take(6).enumerate().map(|(index, artist)| {
        button(format!("artist:{index}"), artist.name.clone(), cx)
    }))
    .children(results.albums.iter().take(6).enumerate().map(|(index, album)| {
        button(format!("album:{index}"), album.title.clone(), cx)
    }))
}

fn tracks(state: &State, title: &str, cx: &mut Context<SurcoApp>) -> Div {
    let rows = state.page_rows();
    heading(title.to_owned())
        .when(rows.is_empty(), |view| view.child(text("desktop-nothing-yet")))
        .children(rows.into_iter().map(|(index, track)| button(format!("page-track:{index}"), track_label(track), cx)))
}

pub(super) fn track_label(track: &surco_core::Track) -> String {
    format!("{} · {}", track.title, track.artist)
}
