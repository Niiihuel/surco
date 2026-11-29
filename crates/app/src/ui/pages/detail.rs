mod artist;
mod chrome;
mod menu;

use gpui_kit::{component::input::Input, prelude::*, *};
use surco_engine::i18n;
use surco_engine::state::{large_cover, Entry, MixKind, Page};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn};
use crate::ui::modals::{localization_args, localized};
use crate::theme::{
    encore, BG_CONTROL, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, DISPLAY_FONT, PANEL_RADIUS,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{button, cover, primary_button, text};

use chrome::{artist_hero, detail_wash, list_hero, DetailChrome};

use super::{
    hero_header, hero_play_button, is_current_track, media_card, section_heading, track_row,
    tracklist_header, tracks_meta,
};

pub(super) fn render_catalog(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let page = app.bridge.state.page.clone();
    let playing_now = app.bridge.state.player.playing;
    let shuffle = app.bridge.state.player.shuffle;

    let reduce_motion = app.bridge.state.settings.reduce_motion;
    match page {
        Page::Artist(artist) => {
            let chrome = DetailChrome::new(format!("detail:artist:{}", artist.id), window, cx);
            let art = app
                .cover(artist.artwork_url.as_deref().map(large_cover).as_deref())
                .or_else(|| app.cover(artist.artwork_url.as_deref()));
            let tint = artist
                .artwork_url
                .as_deref()
                .and_then(|u| app.bridge.state.tints.get(u))
                .copied();
            let kept = app.bridge.state.keeps_page();
            let playing_here = playing_now && app.bridge.state.plays_from(&artist.songs);

            let action_bar = div()
                .px_6()
                .py_4()
                .flex()
                .items_center()
                .gap_4()
                .child(hero_play_button(artist::play_action(playing_here), playing_here, cx))
                .child(icon_btn("page-shuffle", "shuffle", text("desktop-shuffle-on"), 22., 40., shuffle, false, cx))
                .child(crate::ui::follow_pill("artist-follow-pill", "keep", kept, app, cx))
                .children(menu::trigger(&app.bridge.state, cx));

            let mut body = div().px_6().pb_6().flex().flex_col().gap_6();
            if !artist.songs.is_empty() {
                let expanded_state = window.use_keyed_state(
                    SharedString::from(format!("artist-popular-expanded:{}", artist.id)),
                    cx,
                    |_, _| false,
                );
                let expanded = *expanded_state.read(cx);
                let shown_count = artist::popular_visible_count(artist.songs.len(), expanded);
                let mut rows = div().flex().flex_col();
                for (index, track) in artist.songs.iter().take(shown_count).enumerate() {
                    let t_art = app.cover(track.artwork_url.as_deref());
                    let cur = is_current_track(&app.bridge.state, &track.id);
                    let liked = app.bridge.state.is_liked(&track.id);
                    rows = rows.child(track_row(
                        format!("page-track:{index}"),
                        index,
                        track,
                        t_art,
                        cur,
                        playing_now,
                        liked,
                        false,
                        cx,
                    ));
                }
                let (popular_heading, toggle_label) = match surco_engine::i18n::current() {
                    surco_engine::i18n::Language::English => (
                        "Popular",
                        if expanded { "Show less" } else { "See more" },
                    ),
                    surco_engine::i18n::Language::Spanish => (
                        "Populares",
                        if expanded { "Ver menos" } else { "Ver más" },
                    ),
                };
                let mut popular_section = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT_PRIMARY))
                            .child(popular_heading),
                    )
                    .child(rows);
                if artist.songs.len() > artist::POPULAR_COLLAPSED {
                    let toggle_state = expanded_state.clone();
                    popular_section = popular_section.child(
                        div().pt_1().px_4().child(
                            div()
                                .id("artist-popular-toggle")
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(TEXT_SECONDARY))
                                .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    toggle_state.update(cx, |open, _| *open = !*open);
                                    cx.notify();
                                }))
                                .child(toggle_label),
                        ),
                    );
                }
                body = body.child(popular_section);
            }

            body = body
                .children(artist::discography(&artist, app, cx))
                .children(artist::about_card(
                    &app.bridge.state,
                    &artist.id,
                    artist.subscribers.as_deref(),
                    art.clone(),
                    window,
                    cx,
                ))
                .children(artist::fans_shelf(&artist, app, cx));

            let action_bar = chrome.track_action_bar(action_bar);
            let content = div()
                .flex()
                .flex_col()
                .child(artist_hero(artist.name.clone(), artist.subscribers, art, tint))
                .child(detail_wash(action_bar, body, tint));
            chrome.render(content, artist.name, tint, playing_here, reduce_motion, cx)
        }
        Page::Album(album) => {
            let chrome = DetailChrome::new(format!("detail:album:{}", album.id), window, cx);
            let art = app
                .cover(album.artwork_url.as_deref().map(large_cover).as_deref())
                .or_else(|| app.cover(album.artwork_url.as_deref()));
            let tint = album
                .artwork_url
                .as_deref()
                .and_then(|u| app.bridge.state.tints.get(u))
                .copied();
            let kept = app.bridge.state.keeps_page();
            let downloaded = app.bridge.state.page_downloaded().unwrap_or(false);
            let playing_here = playing_now && app.bridge.state.plays_from(&album.tracks);
            let meta = format!("{} · {}", album.artist, tracks_meta(&album.tracks));

            let action_bar = div()
                .px_6()
                .py_4()
                .flex()
                .items_center()
                .gap_4()
                .child(hero_play_button("page-play", playing_here, cx))
                .child(icon_btn("page-shuffle", "shuffle", text("desktop-shuffle-on"), 22., 40., shuffle, false, cx))
                .child(icon_btn(
                    "keep",
                    if kept { "added-circle" } else { "add-circle" },
                    if kept { text("desktop-in-library") } else { text("desktop-save") },
                    24.,
                    40.,
                    kept,
                    false,
                    cx,
                ))
                .child(icon_btn(
                    "page-download",
                    if downloaded { "downloaded" } else { "download-circle" },
                    if downloaded { text("desktop-remove-download") } else { text("desktop-download-offline") },
                    22.,
                    40.,
                    downloaded,
                    false,
                    cx,
                ))
                .children(menu::trigger(&app.bridge.state, cx));

            let mut rows = div().flex().flex_col();
            for (index, track) in album.tracks.iter().enumerate() {
                let t_art = app.cover(track.artwork_url.as_deref());
                let cur = is_current_track(&app.bridge.state, &track.id);
                let liked = app.bridge.state.is_liked(&track.id);
                rows = rows.child(track_row(
                    format!("page-track:{index}"),
                    index,
                    track,
                    t_art,
                    cur,
                    playing_now,
                    liked,
                    false,
                    cx,
                ));
            }

            let hero = hero_header(None, text("common-album").to_uppercase(), album.title.clone(), meta, art, false, Some("music"));
            let body = div().px_6().pb_6().flex().flex_col().child(tracklist_header(false)).child(rows);
            let content = div()
                .flex()
                .flex_col()
                .child(list_hero(hero, tint))
                .child(detail_wash(chrome.track_action_bar(action_bar), body, tint));
            chrome.render(content, album.title, tint, playing_here, reduce_motion, cx)
        }
        Page::Song(track) => {
            let chrome = DetailChrome::new(format!("detail:song:{}", track.id), window, cx);
            let art = app
                .cover(track.artwork_url.as_deref().map(large_cover).as_deref())
                .or_else(|| app.cover(track.artwork_url.as_deref()));
            let tint = track
                .artwork_url
                .as_deref()
                .and_then(|u| app.bridge.state.tints.get(u))
                .copied();
            let liked = app.bridge.state.is_liked(&track.id);
            let saved = app.bridge.state.is_saved(&track.id);
            let cur = is_current_track(&app.bridge.state, &track.id);
            let meta = match &track.album {
                Some(a) => format!("{} · {a}", track.artist),
                None => track.artist.clone(),
            };

            let action_bar = div()
                .px_6()
                .py_4()
                .flex()
                .items_center()
                .gap_4()
                .child(hero_play_button("page-play", cur && playing_now, cx))
                .child(icon_btn(
                    "do:like:page-track:0",
                    if liked { "added-circle" } else { "add-circle" },
                    if liked { text("desktop-remove-like") } else { text("common-like") },
                    24.,
                    40.,
                    liked,
                    false,
                    cx,
                ))
                .child(icon_btn(
                    if saved { "do:unsave:page-track:0" } else { "do:save:page-track:0" },
                    if saved { "downloaded" } else { "download-circle" },
                    if saved { text("desktop-remove-download") } else { text("desktop-download-offline") },
                    22.,
                    40.,
                    saved,
                    false,
                    cx,
                ))
                .child(icon_btn("more:page-track:0", "more", text("common-song-options"), 20., 36., false, false, cx));

            let content = div()
                .flex()
                .flex_col()
                .child(hero_header(
                    tint,
                    text("common-song").to_uppercase(),
                    track.title.clone(),
                    meta,
                    art,
                    false,
                    Some("music"),
                ))
                .child(chrome.track_action_bar(action_bar));
            chrome.render(content, track.title, tint, cur && playing_now, reduce_motion, cx)
        }
        Page::Mix(mix) => {
            let chrome = DetailChrome::new(format!("detail:mix:{}", mix.key()), window, cx);
            let (eyebrow, title) = match &mix.kind {
                MixKind::Moment => (text("desktop-moment").to_uppercase(), text("desktop-moment").to_owned()),
                MixKind::Artist(seed) => (text("desktop-made-for-you").to_uppercase(), format!("Mix · {}", seed.artist)),
                MixKind::Repeat => (text("desktop-made-for-you").to_uppercase(), text("desktop-mix-repeat").to_owned()),
            };
            let first_url = mix.tracks.first().and_then(|t| t.artwork_url.as_deref());
            let art = app
                .cover(first_url.map(large_cover).as_deref())
                .or_else(|| app.cover(first_url));
            let tint = first_url
                .and_then(|u| app.bridge.state.tints.get(u))
                .copied();
            let playing_here = playing_now && app.bridge.state.plays_from(&mix.tracks);
            let meta = tracks_meta(&mix.tracks);

            let action_bar = div()
                .px_6()
                .py_4()
                .flex()
                .items_center()
                .gap_4()
                .child(hero_play_button("page-play", playing_here, cx))
                .child(icon_btn("page-shuffle", "shuffle", text("desktop-shuffle-on"), 22., 40., shuffle, false, cx));

            let mut rows = div().flex().flex_col();
            for (index, track) in mix.tracks.iter().enumerate() {
                let t_art = app.cover(track.artwork_url.as_deref());
                let cur = is_current_track(&app.bridge.state, &track.id);
                let liked = app.bridge.state.is_liked(&track.id);
                rows = rows.child(track_row(
                    format!("page-track:{index}"),
                    index,
                    track,
                    t_art,
                    cur,
                    playing_now,
                    liked,
                    true,
                    cx,
                ));
            }

            let hero = hero_header(None, eyebrow, title.clone(), meta, art, false, Some("music"));
            let body = div().px_6().pb_6().flex().flex_col().child(tracklist_header(true)).child(rows);
            let content = div()
                .flex()
                .flex_col()
                .child(list_hero(hero, tint))
                .child(detail_wash(chrome.track_action_bar(action_bar), body, tint));
            chrome.render(content, title, tint, playing_here, reduce_motion, cx)
        }
        _ => div(),
    }
}

pub(super) fn render_collection(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let page = app.bridge.state.page.clone();
    if matches!(page, Page::Library) {
        return render_library_overview(app, cx);
    }

    let id = match &page {
        Page::Liked => "detail:liked".to_owned(),
        Page::Downloads => "detail:downloads".to_owned(),
        Page::Playlist(id) => format!("detail:playlist:{id}"),
        _ => return div(),
    };
    let chrome = DetailChrome::new(id, window, cx);
    let reduce_motion = app.bridge.state.settings.reduce_motion;
    let playing_now = app.bridge.state.player.playing;
    let shuffle = app.bridge.state.player.shuffle;
    let playlist_id = match page {
        Page::Playlist(id) => Some(id),
        _ => None,
    };
    let (eyebrow, title, picture_key, fallback_icon, default_tint) = match &page {
        Page::Liked => (
            text("desktop-playlist-eyebrow"),
            text("common-liked-songs").to_owned(),
            None,
            Some("heart-fill"),
            Some(surco_engine::Color::rgb(78, 56, 152)),
        ),
        Page::Downloads => (
            text("desktop-playlist-eyebrow"),
            text("common-downloads").to_owned(),
            None,
            Some("download"),
            Some(surco_engine::Color::rgb(26, 94, 62)),
        ),
        Page::Playlist(id) => {
            let pl = app.bridge.state.collection.playlist(*id);
            (
                text("desktop-playlist-eyebrow"),
                pl.map(|p| p.name.clone())
                    .unwrap_or_else(|| text("common-playlist").to_owned()),
                pl.and_then(|p| p.picture.clone().or_else(|| p.cover().cloned())),
                Some("music"),
                None,
            )
        }
        _ => ("", String::new(), None, None, None),
    };

    let rows_data: Vec<(usize, surco_core::Track)> = app
        .bridge
        .state
        .page_rows()
        .into_iter()
        .map(|(i, t)| (i, t.clone()))
        .collect();
    let tracks_only: Vec<surco_core::Track> = rows_data.iter().map(|(_, t)| t.clone()).collect();
    let playing_here = playing_now && app.bridge.state.plays_from(&tracks_only);
    let art_url = picture_key.as_deref().or_else(|| {
        rows_data
            .first()
            .and_then(|(_, t)| t.artwork_url.as_deref())
    });
    let header_art = app
        .cover(art_url.map(large_cover).as_deref())
        .or_else(|| app.cover(art_url));
    let tint = default_tint.or_else(|| art_url.and_then(|u| app.bridge.state.tints.get(u)).copied());
    let downloaded = app.bridge.state.page_downloaded().unwrap_or(false);
    let page_searching = app.bridge.state.page_searching;
    let page_search = app.bridge.state.page_search.clone();
    let search_input = page_searching.then(|| {
        app.text_input("page-query", &page_search, text("desktop-search-page"), window, cx)
    });
    let active_sort = app.bridge.state.page_sort.as_ref().map(|s| s.key.clone());

    let mut action_left = div()
        .flex()
        .items_center()
        .gap_4()
        .child(hero_play_button("page-play", playing_here, cx))
        .child(icon_btn("page-shuffle", "shuffle", text("desktop-shuffle-on"), 22., 40., shuffle, false, cx))
        .child(icon_btn(
            "page-download",
            if downloaded { "downloaded" } else { "download-circle" },
            if downloaded { text("desktop-remove-download") } else { text("desktop-download-offline") },
            22.,
            40.,
            downloaded,
            false,
            cx,
        ));

    if playlist_id.is_some() {
        action_left = action_left
            .child(icon_btn("playlist-picture", "picture", text("desktop-profile-picture"), 20., 36., false, false, cx))
            .child(icon_btn("playlist-share", "handoff", text("desktop-share"), 18., 36., false, false, cx))
            .child(icon_btn("playlist-delete", "close", text("common-delete"), 18., 36., false, false, cx))
            .children(menu::trigger(&app.bridge.state, cx));
    }

    let sorts = [
        ("own", text("desktop-sort-list-order")),
        ("title", text("common-title")),
        ("artist", text("common-artist")),
        ("album", text("common-album")),
        ("duration", text("desktop-duration")),
    ];

    let action_right = div()
        .flex()
        .items_center()
        .gap_2()
        .when_some(search_input, |d, input| {
            d.child(
                div()
                    .w(px(200.))
                    .px_2p5()
                    .py_1()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(Input::new(&input).appearance(false)),
            )
        })
        .child(icon_btn("page-search", "search", text("desktop-search-page"), 16., 32., page_searching, false, cx))
        .children(sorts.into_iter().map(|(key, label)| {
            let is_active = match &active_sort {
                None => key == "own",
                Some(k) => k == key,
            };
            div()
                .id(SharedString::from(format!("page-sort:{key}")))
                .px_2p5()
                .py_1()
                .rounded_full()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .bg(if is_active { rgb(TEXT_PRIMARY) } else { rgb(BG_CONTROL) })
                .text_color(if is_active { rgb(encore::BACKGROUND_PRESS) } else { rgb(TEXT_SECONDARY) })
                .hover(|s| s.bg(if is_active { rgb(0xEAEAEA) } else { rgb(BG_HOVER) }))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(
                        surco_engine::UiAction::Clicked { id: format!("page-sort:{key}") },
                        cx,
                    );
                }))
                .child(label)
        }));

    let action_bar = div()
        .px_6()
        .py_4()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(action_left)
        .child(action_right);

    let mut body = div().px_6().pb_6().flex().flex_col().gap_3();

    if rows_data.is_empty() {
        body = body.child(
            div()
                .py_8()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .child(text("desktop-nothing-yet")),
        );
    } else {
        let mut list = div().flex().flex_col();
        for (orig_index, track) in &rows_data {
            let t_art = app.cover(track.artwork_url.as_deref());
            let cur = is_current_track(&app.bridge.state, &track.id);
            let liked = app.bridge.state.is_liked(&track.id);
            list = list.child(track_row(
                format!("page-track:{orig_index}"),
                *orig_index,
                track,
                t_art,
                cur,
                playing_now,
                liked,
                true,
                cx,
            ));
        }
        body = body.child(tracklist_header(true)).child(list);
    }

    if playlist_id.is_some() {
        let suggestions: Vec<surco_core::Track> =
            app.bridge.state.suggestions().into_iter().cloned().collect();
        if !suggestions.is_empty() {
            let mut sug = div().flex().flex_col().gap_1();
            for (index, track) in suggestions.iter().take(10).enumerate() {
                let t_art = app.cover(track.artwork_url.as_deref());
                sug = sug.child(
                    div()
                        .h(px(52.))
                        .px_3()
                        .rounded(px(CONTROL_RADIUS))
                        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(cover(t_art, px(40.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(track.title.clone()))
                                .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).truncate().child(track.artist.clone())),
                        )
                        .child(button(format!("suggested-add:{index}"), text("common-recommended-add"), cx)),
                );
            }
            body = body
                .child(
                    div()
                        .pt_4()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(section_heading(text("common-recommended")))
                        .child(button("suggested", text("common-recommended-refresh"), cx)),
                )
                .child(sug);
        }
    }

    let hero = hero_header(None, eyebrow, title.clone(), tracks_meta(&tracks_only), header_art, false, fallback_icon);
    let content = div()
        .flex()
        .flex_col()
        .child(list_hero(hero, tint))
        .child(detail_wash(chrome.track_action_bar(action_bar), body, tint));
    chrome.render(content, title, tint, playing_here, reduce_motion, cx)
}

fn render_library_overview(app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    let playlists = app.bridge.state.collection.playlists.clone();
    let kept = app.bridge.state.collection.kept.clone();
    let mut shelf = div().flex().flex_wrap().gap_3();
    for (index, playlist) in playlists.iter().enumerate() {
        let art_url = playlist
            .picture
            .as_deref()
            .or_else(|| playlist.cover().map(String::as_str));
        shelf = shelf.child(media_card(
            format!("playlist:{index}"),
            playlist.name.clone(),
            tracks_meta(&playlist.tracks),
            art_url,
            false,
            app,
            cx,
        ));
    }
    for (index, entry) in kept.iter().enumerate() {
        let is_artist = matches!(entry, Entry::Artist(_));
        shelf = shelf.child(media_card(
            format!("kept:{index}"),
            entry.title().to_owned(),
            if is_artist { text("common-artist") } else { text("common-album") },
            entry.artwork().as_deref(),
            is_artist,
            app,
            cx,
        ));
    }
    div()
        .p_6()
        .flex()
        .flex_col()
        .gap_4()
        .child(div().text_2xl().font_weight(FontWeight::BOLD).child(text("common-library")))
        .child(
            div()
                .flex()
                .gap_2()
                .child(button("liked", text("common-liked-songs"), cx))
                .child(button("downloads", text("common-downloads"), cx))
                .child(button("playlist-new", text("common-create-playlist"), cx))
                .child(button("import-open", text("common-import"), cx)),
        )
        .child(shelf)
}

pub(super) fn render_account_pages(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let playing_now = app.bridge.state.player.playing;
    match &app.bridge.state.page {
        Page::Profile => {
            let profile = app.bridge.state.profile.clone();
            let draft = app.bridge.state.profile_draft.clone();
            let art = app.cover(profile.picture.as_deref());
            let tint = profile
                .picture
                .as_deref()
                .and_then(|u| app.bridge.state.tints.get(u))
                .copied();
            let top_tracks = app.bridge.state.top_tracks();
            let summary = app.bridge.state.replay();

            let mut body = div().px_6().pb_6().flex().flex_col().gap_4().child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(if let Some(name_draft) = draft {
                        let input = app.text_input("profile-name", &name_draft, text("desktop-profile-name"), window, cx);
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).child(Input::new(&input)))
                            .child(primary_button("profile-save", text("desktop-save"), cx))
                            .child(button("profile-cancel", text("common-cancel"), cx))
                    } else {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(button("profile-edit", text("desktop-profile-details"), cx))
                            .child(button("profile-picture", text("desktop-profile-picture"), cx))
                            .when(profile.picture.is_some(), |d| {
                                d.child(button("profile-picture-remove", text("common-remove"), cx))
                            })
                            .child(button("replay", format!("Replay · {} min", summary.minutes), cx))
                            .child(button("account-handoff", text("desktop-handoff"), cx))
                    }),
            );

            if !top_tracks.is_empty() {
                let mut rows = div().flex().flex_col();
                for (index, track) in top_tracks.iter().take(10).enumerate() {
                    let t_art = app.cover(track.artwork_url.as_deref());
                    let cur = is_current_track(&app.bridge.state, &track.id);
                    let liked = app.bridge.state.is_liked(&track.id);
                    rows = rows.child(track_row(
                        format!("top-track:{index}"),
                        index,
                        track,
                        t_art,
                        cur,
                        playing_now,
                        liked,
                        true,
                        cx,
                    ));
                }
                body = body
                    .child(section_heading(text("common-songs-heading")))
                    .child(tracklist_header(true))
                    .child(rows);
            }

            div()
                .flex()
                .flex_col()
                .child(hero_header(
                    tint,
                    text("desktop-profile").to_uppercase(),
                    profile.shown().to_owned(),
                    format!("{} min · Replay", summary.minutes),
                    art,
                    true,
                    Some("profile"),
                ))
                .child(body)
        }
        Page::News => {
            let news = app.bridge.state.collection.news.clone();
            let update = app.bridge.state.update.clone();
            let music_state = window.use_keyed_state("news-filter-music", cx, |_, _| false);
            let music_on = *music_state.read(cx);
            let mut view = div().flex().flex_col();

            if let Some(rel) = update {
                view = view.child(
                    div()
                        .mb_8()
                        .flex()
                        .items_center()
                        .gap_4()
                        .py_3()
                        .px_4()
                        .rounded(px(4.))
                        .bg(rgb(0x0D72EA))
                        .child(glyph("info", 24., 0xFFFFFF))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_base()
                                .text_color(rgb(0xFFFFFF))
                                .child(localized!("desktop-update-toast", version = rel.version.as_str())),
                        )
                        .child(
                            div()
                                .id("update-get")
                                .h(px(32.))
                                .px_4()
                                .rounded_full()
                                .flex()
                                .items_center()
                                .bg(rgb(0xFFFFFF))
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x000000))
                                .cursor_pointer()
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.dispatch(UiAction::Clicked { id: "update-get".into() }, cx);
                                }))
                                .child(text("desktop-update")),
                        ),
                );
            }

            let patches = div()
                .id("news-patches")
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_SECONDARY))
                .cursor_pointer()
                .hover(|s| s.text_color(rgb(TEXT_PRIMARY)).underline())
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: "patches".into() }, cx);
                }))
                .child(text("common-patches"));
            view = view
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(32.)).font_weight(FontWeight::BOLD).child(text("desktop-news")))
                        .child(patches),
                )
                .child(div().mt_1().text_base().text_color(rgb(TEXT_SECONDARY)).child(text("desktop-news-subtitle")))
                .child(
                    div().mt_4().flex().child(
                        div()
                            .id("news-filter-music")
                            .h(px(32.))
                            .px_3()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .cursor_pointer()
                            .when(music_on, |d| d.bg(rgb(0xFFFFFF)).text_color(rgb(0x000000)))
                            .when(!music_on, |d| {
                                d.bg(rgba(0xFFFFFF1A))
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .hover(|s| s.bg(rgba(0xFFFFFF24)))
                            })
                            .on_click(cx.listener(move |_, _, _, cx| {
                                music_state.update(cx, |on, _| *on = !*on);
                                cx.notify();
                            }))
                            .child(text("desktop-news-filter-music")),
                    ),
                );

            if news.is_empty() {
                view = view.child(
                    div().mt(px(64.)).w_full().flex().justify_center().child(
                        div()
                            .max_w(px(640.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_4()
                            .text_center()
                            .child(div().text_size(px(32.)).font_weight(FontWeight::BOLD).child(text("desktop-news-empty-title")))
                            .child(div().text_base().text_color(rgb(TEXT_PRIMARY)).child(text("desktop-news-empty-detail"))),
                    ),
                );
            }

            for (section_fresh, heading) in [(true, "desktop-news-new"), (false, "desktop-news-earlier")] {
                let rows: Vec<usize> = news
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, fresh))| *fresh == section_fresh)
                    .map(|(index, _)| index)
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                view = view.child(
                    div()
                        .mt_5()
                        .mb_2()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(text(heading)),
                );
                let mut list = div().flex().flex_col();
                for (position, index) in rows.into_iter().enumerate() {
                    if position > 0 {
                        list = list.child(div().h(px(1.)).w_full().bg(rgba(0xFFFFFF1A)));
                    }
                    let (album, _) = &news[index];
                    let art = app.cover(album.artwork_url.as_deref());
                    let kind = if album.year.is_empty() {
                        text("common-album").to_owned()
                    } else {
                        format!("{} • {}", text("common-album"), album.year)
                    };
                    let row = SharedString::from(format!("news-row:{index}"));
                    list = list.child(
                        div()
                            .id(row.clone())
                            .group(row.clone())
                            .flex()
                            .items_center()
                            .gap_6()
                            .px_4()
                            .py_4()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xFFFFFF1A)))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: format!("news:{index}") }, cx);
                            }))
                            .child(cover(art, px(112.)).shadow_lg())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).truncate().child(kind))
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(TEXT_PRIMARY))
                                            .truncate()
                                            .hover(|s| s.underline())
                                            .child(album.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(TEXT_SECONDARY))
                                            .truncate()
                                            .child(album.artist.clone().unwrap_or_default()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_8()
                                    .opacity(0.)
                                    .group_hover(row.clone(), |s| s.opacity(1.))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("news-play:{index}")))
                                            .size(px(32.))
                                            .rounded_full()
                                            .bg(rgb(0xFFFFFF))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                cx.stop_propagation();
                                                app.dispatch(UiAction::Clicked { id: format!("tile-play:news:{index}") }, cx);
                                            }))
                                            .child(glyph("play", 14., 0x000000)),
                                    ),
                            ),
                    );
                }
                view = view.child(list);
            }
            view
        }
        Page::Patches => {
            let patches = app.bridge.state.patches.clone();
            let mut view = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_2xl().font_family(DISPLAY_FONT).child(text("common-patches")));
            match patches {
                None => view = view.child("…"),
                Some(Err(err)) => {
                    view = view
                        .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(err))
                        .child(button("patches-retry", text("common-retry"), cx));
                }
                Some(Ok(list)) => {
                    for patch in list {
                        let body = patch
                            .notes
                            .iter()
                            .filter_map(|n| match n {
                                surco_engine::update::Note::Text(t) => Some(t.as_str()),
                                surco_engine::update::Note::Picture(_)
                                | surco_engine::update::Note::Video(_) => None,
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        view = view.child(
                            div()
                                .p_4()
                                .rounded(px(PANEL_RADIUS))
                                .bg(rgb(BG_ELEVATED))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(div().font_weight(FontWeight::BOLD).child(patch.version))
                                .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(body)),
                        );
                    }
                }
            }
            view
        }
        _ => div(),
    }
}
