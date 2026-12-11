mod artist;
mod chrome;
mod menu;
mod playlist;
pub(crate) use playlist::select_bar;

use gpui_kit::{
    base::ElementExt,
    component::button::{Button, ButtonVariants},
    prelude::*,
    *,
};
use surco_core::ArtistRef;
use surco_engine::backend::Release;
use surco_engine::i18n;
use surco_engine::state::{large_cover, Entry, MixKind, Page, State, Updating};
use surco_engine::update::Note;
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::icons::{glyph, icon_btn};
use crate::theme::{
    BG_ELEVATED, BG_SURFACE, DISPLAY_FONT, PANEL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::mobile::{detail_back, TOUCH_TARGET};
use crate::ui::modals::{localization_args, localized};
use crate::ui::{button, cover, text};

use chrome::{artist_hero, detail_wash, list_hero, DetailChrome};

pub(in crate::ui::pages) use playlist::{track_table, Table};

use super::{
    hero_header, hero_play_button, is_current_track, media_card, section_heading, tracks_meta,
};

pub(super) fn render_catalog(
    app: &mut SurcoApp,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let page = app.bridge.state.page.clone();
    let playing_now = app.bridge.state.player.playing;
    let shuffle = app.bridge.state.player.shuffle;

    let reduce_motion = app.bridge.state.settings.reduce_motion;
    let phone = crate::ui::mobile_layout();
    let inset = if phone { 16. } else { 24. };
    match page {
        Page::Artist(artist) => {
            let chrome = DetailChrome::new(format!("detail:artist:{}", artist.id), app, window, cx);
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

            let action_bar = if phone {
                playlist::phone_row(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(crate::ui::follow_pill(
                            "artist-follow-pill",
                            "keep",
                            kept,
                            app,
                            cx,
                        ))
                        .children(menu::trigger(&app.bridge.state, cx)),
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(icon_btn(
                            "page-shuffle",
                            "shuffle",
                            text("desktop-shuffle-on"),
                            28.,
                            TOUCH_TARGET,
                            shuffle,
                            false,
                            cx,
                        ))
                        .child(hero_play_button(
                            artist::play_action(playing_here),
                            playing_here,
                            cx,
                        )),
                )
            } else {
                div()
                    .px(px(inset))
                    .py_4()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(hero_play_button(
                        artist::play_action(playing_here),
                        playing_here,
                        cx,
                    ))
                    .child(icon_btn(
                        "page-shuffle",
                        "shuffle",
                        text("desktop-shuffle-on"),
                        28.,
                        44.,
                        shuffle,
                        false,
                        cx,
                    ))
                    .child(crate::ui::follow_pill(
                        "artist-follow-pill",
                        "keep",
                        kept,
                        app,
                        cx,
                    ))
                    .children(menu::trigger(&app.bridge.state, cx))
            };

            let mut body = div().px(px(inset)).pb_6().flex().flex_col().gap_6();
            if !artist.songs.is_empty() {
                let expanded_state = window.use_keyed_state(
                    SharedString::from(format!("artist-popular-expanded:{}", artist.id)),
                    cx,
                    |_, _| false,
                );
                let expanded = *expanded_state.read(cx);
                let shown_count = artist::popular_visible_count(artist.songs.len(), expanded);
                let rows_data: Vec<(usize, surco_core::Track)> = artist
                    .songs
                    .iter()
                    .take(shown_count)
                    .cloned()
                    .enumerate()
                    .collect();
                let table = Table {
                    row: "page-track",
                    cover: true,
                    index: true,
                    header: false,
                    sortable: false,
                    albums: false,
                    dates: false,
                };
                let rows = track_table(app, None, &rows_data, table, 0., width - 2. * inset, cx);
                let (popular_heading, toggle_label) = match surco_engine::i18n::current() {
                    surco_engine::i18n::Language::English => {
                        ("Popular", if expanded { "Show less" } else { "See more" })
                    }
                    surco_engine::i18n::Language::Spanish => {
                        ("Populares", if expanded { "Ver menos" } else { "Ver más" })
                    }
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
                .children(artist::videos_shelf(&artist, app, cx))
                .children(artist::about_card(
                    &app.bridge.state,
                    &artist.id,
                    artist.subscribers.as_deref(),
                    art.clone(),
                    window,
                    cx,
                ))
                .children(artist::related_shelf(&artist, app, cx))
                .children(artist::fans_shelf(&artist, app, cx));

            let action_bar = chrome.track_action_bar(action_bar);
            let content = div()
                .flex()
                .flex_col()
                .child(artist_hero(
                    artist.name.clone(),
                    artist.subscribers,
                    art,
                    tint,
                    reduce_motion,
                ))
                .child(detail_wash(action_bar, body, tint));
            chrome.render(
                content,
                artist.name,
                tint,
                playing_here,
                reduce_motion,
                window,
                cx,
            )
        }
        Page::Album(album) => {
            let mut chrome =
                DetailChrome::new(format!("detail:album:{}", album.id), app, window, cx);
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

            let action_bar = if phone {
                playlist::phone_row(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(icon_btn(
                            "keep",
                            if kept { "added-circle" } else { "add-circle" },
                            if kept {
                                text("desktop-in-library")
                            } else {
                                text("desktop-save")
                            },
                            24.,
                            TOUCH_TARGET,
                            kept,
                            false,
                            cx,
                        ))
                        .child(icon_btn(
                            "page-download",
                            if downloaded {
                                "downloaded"
                            } else {
                                "download-circle"
                            },
                            if downloaded {
                                text("desktop-remove-download")
                            } else {
                                text("desktop-download-offline")
                            },
                            22.,
                            TOUCH_TARGET,
                            downloaded,
                            false,
                            cx,
                        ))
                        .children(menu::trigger(&app.bridge.state, cx)),
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(icon_btn(
                            "page-shuffle",
                            "shuffle",
                            text("desktop-shuffle-on"),
                            22.,
                            TOUCH_TARGET,
                            shuffle,
                            false,
                            cx,
                        ))
                        .child(hero_play_button("page-play", playing_here, cx)),
                )
            } else {
                div()
                    .px(px(inset))
                    .py_4()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(hero_play_button("page-play", playing_here, cx))
                    .child(icon_btn(
                        "page-shuffle",
                        "shuffle",
                        text("desktop-shuffle-on"),
                        22.,
                        40.,
                        shuffle,
                        false,
                        cx,
                    ))
                    .child(icon_btn(
                        "keep",
                        if kept { "added-circle" } else { "add-circle" },
                        if kept {
                            text("desktop-in-library")
                        } else {
                            text("desktop-save")
                        },
                        24.,
                        40.,
                        kept,
                        false,
                        cx,
                    ))
                    .child(icon_btn(
                        "page-download",
                        if downloaded {
                            "downloaded"
                        } else {
                            "download-circle"
                        },
                        if downloaded {
                            text("desktop-remove-download")
                        } else {
                            text("desktop-download-offline")
                        },
                        22.,
                        40.,
                        downloaded,
                        false,
                        cx,
                    ))
                    .children(menu::trigger(&app.bridge.state, cx))
            };

            let rows_data: Vec<(usize, surco_core::Track)> =
                album.tracks.iter().cloned().enumerate().collect();
            let table = Table {
                row: "page-track",
                cover: false,
                index: true,
                header: true,
                sortable: false,
                albums: false,
                dates: false,
            };
            // Inside the page body's 24px gutter, so the sticky head lines up with the rows.
            let tracks = track_table(app, Some(&mut chrome), &rows_data, table, inset, width, cx);
            let hero = hero_header(
                width,
                None,
                text("common-album").to_uppercase(),
                album.title.clone(),
                meta,
                art,
                false,
                Some("music"),
            );
            let body = div().px(px(inset)).pb_6().flex().flex_col().child(tracks);
            let content = div()
                .flex()
                .flex_col()
                .child(list_hero(hero, tint))
                .child(detail_wash(chrome.track_action_bar(action_bar), body, tint));
            chrome.render(
                content,
                album.title,
                tint,
                playing_here,
                reduce_motion,
                window,
                cx,
            )
        }
        Page::Song(track) => {
            let chrome = DetailChrome::new(format!("detail:song:{}", track.id), app, window, cx);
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

            let action_bar = if phone {
                playlist::phone_row(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(icon_btn(
                            "do:like:page-track:0",
                            if liked { "added-circle" } else { "add-circle" },
                            if liked {
                                text("desktop-remove-like")
                            } else {
                                text("common-like")
                            },
                            24.,
                            TOUCH_TARGET,
                            liked,
                            false,
                            cx,
                        ))
                        .child(icon_btn(
                            if saved {
                                "do:unsave:page-track:0"
                            } else {
                                "do:save:page-track:0"
                            },
                            if saved {
                                "downloaded"
                            } else {
                                "download-circle"
                            },
                            if saved {
                                text("desktop-remove-download")
                            } else {
                                text("desktop-download-offline")
                            },
                            22.,
                            TOUCH_TARGET,
                            saved,
                            false,
                            cx,
                        ))
                        .child(icon_btn(
                            "more:page-track:0",
                            "more",
                            text("common-song-options"),
                            20.,
                            TOUCH_TARGET,
                            false,
                            false,
                            cx,
                        )),
                    div().flex().items_center().gap_2().child(hero_play_button(
                        "page-play",
                        cur && playing_now,
                        cx,
                    )),
                )
            } else {
                div()
                    .px_6()
                    .py_4()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(hero_play_button("page-play", cur && playing_now, cx))
                    .child(icon_btn(
                        "do:like:page-track:0",
                        if liked { "added-circle" } else { "add-circle" },
                        if liked {
                            text("desktop-remove-like")
                        } else {
                            text("common-like")
                        },
                        24.,
                        40.,
                        liked,
                        false,
                        cx,
                    ))
                    .child(icon_btn(
                        if saved {
                            "do:unsave:page-track:0"
                        } else {
                            "do:save:page-track:0"
                        },
                        if saved {
                            "downloaded"
                        } else {
                            "download-circle"
                        },
                        if saved {
                            text("desktop-remove-download")
                        } else {
                            text("desktop-download-offline")
                        },
                        22.,
                        40.,
                        saved,
                        false,
                        cx,
                    ))
                    .child(icon_btn(
                        "more:page-track:0",
                        "more",
                        text("common-song-options"),
                        20.,
                        36.,
                        false,
                        false,
                        cx,
                    ))
            };

            let content = div()
                .flex()
                .flex_col()
                .child(hero_header(
                    width,
                    tint,
                    text("common-song").to_uppercase(),
                    track.title.clone(),
                    meta,
                    art,
                    false,
                    Some("music"),
                ))
                .child(chrome.track_action_bar(action_bar));
            chrome.render(
                content,
                track.title,
                tint,
                cur && playing_now,
                reduce_motion,
                window,
                cx,
            )
        }
        Page::Mix(mix) => {
            let mut chrome =
                DetailChrome::new(format!("detail:mix:{}", mix.key()), app, window, cx);
            let (eyebrow, title) = match &mix.kind {
                MixKind::Moment => (
                    text("desktop-moment").to_uppercase(),
                    text("desktop-moment").to_owned(),
                ),
                MixKind::Artist(seed) => (
                    text("desktop-made-for-you").to_uppercase(),
                    format!("Mix · {}", seed.artist),
                ),
                MixKind::Repeat => (
                    text("desktop-made-for-you").to_uppercase(),
                    text("desktop-mix-repeat").to_owned(),
                ),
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

            let action_bar = if phone {
                playlist::phone_row(
                    div(),
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(icon_btn(
                            "page-shuffle",
                            "shuffle",
                            text("desktop-shuffle-on"),
                            22.,
                            TOUCH_TARGET,
                            shuffle,
                            false,
                            cx,
                        ))
                        .child(hero_play_button("page-play", playing_here, cx)),
                )
            } else {
                div()
                    .px_6()
                    .py_4()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(hero_play_button("page-play", playing_here, cx))
                    .child(icon_btn(
                        "page-shuffle",
                        "shuffle",
                        text("desktop-shuffle-on"),
                        22.,
                        40.,
                        shuffle,
                        false,
                        cx,
                    ))
            };

            let rows_data: Vec<(usize, surco_core::Track)> =
                mix.tracks.iter().cloned().enumerate().collect();
            let table = Table {
                row: "page-track",
                cover: true,
                index: true,
                header: true,
                sortable: false,
                albums: true,
                dates: false,
            };
            // Inside the page body's 24px gutter, so the sticky head lines up with the rows.
            let tracks = track_table(app, Some(&mut chrome), &rows_data, table, 24., width, cx);
            let hero = hero_header(
                width,
                None,
                eyebrow,
                title.clone(),
                meta,
                art,
                false,
                Some("music"),
            );
            let body = div().px_6().pb_6().flex().flex_col().child(tracks);
            let content = div()
                .flex()
                .flex_col()
                .child(list_hero(hero, tint))
                .child(detail_wash(chrome.track_action_bar(action_bar), body, tint));
            chrome.render(
                content,
                title,
                tint,
                playing_here,
                reduce_motion,
                window,
                cx,
            )
        }
        _ => div(),
    }
}

pub(super) fn render_collection(
    app: &mut SurcoApp,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let page = app.bridge.state.page.clone();
    if matches!(page, Page::Library) {
        return render_library_overview(app, window, cx);
    }
    if let Page::Playlist(id) = page {
        return playlist::render(app, id, width, window, cx);
    }

    let id = match &page {
        Page::Liked => "detail:liked".to_owned(),
        Page::Downloads => "detail:downloads".to_owned(),
        _ => return div(),
    };
    let mut chrome = DetailChrome::new(id, app, window, cx);
    let reduce_motion = app.bridge.state.settings.reduce_motion;
    let playing_now = app.bridge.state.player.playing;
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
        _ => ("", String::new(), None::<String>, None, None),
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
    let tint =
        default_tint.or_else(|| art_url.and_then(|u| app.bridge.state.tints.get(u)).copied());
    let compact = width < 680.;
    let inset = if compact { 16. } else { 24. };
    let actions = playlist::BarActions {
        download: "page-download".into(),
        downloaded: app.bridge.state.page_downloaded().unwrap_or(false),
        invite: None,
        dated: false,
    };
    let action_bar = playlist::bar(app, &actions, playing_here, width, window, cx);

    let mut body = div().px(px(inset)).pb_6().flex().flex_col();
    if rows_data.is_empty() {
        body = body.child(
            div()
                .py_8()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .child(text("desktop-nothing-yet")),
        );
    } else {
        let table = Table {
            row: "page-track",
            cover: true,
            index: true,
            header: true,
            sortable: true,
            albums: true,
            dates: false,
        };
        body = body.child(track_table(
            app,
            Some(&mut chrome),
            &rows_data,
            table,
            inset,
            width,
            cx,
        ));
    }

    let hero = hero_header(
        width,
        None,
        eyebrow,
        title.clone(),
        tracks_meta(&tracks_only),
        header_art,
        false,
        fallback_icon,
    );
    let content = div()
        .flex()
        .flex_col()
        .child(list_hero(hero, tint))
        .child(detail_wash(chrome.track_action_bar(action_bar), body, tint));
    chrome.render(
        content,
        title,
        tint,
        playing_here,
        reduce_motion,
        window,
        cx,
    )
}

fn render_library_overview(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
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
            if is_artist {
                text("common-artist")
            } else {
                text("common-album")
            },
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
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .child(text("common-library")),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .child(button("liked", text("common-liked-songs"), cx))
                .child(button("downloads", text("common-downloads"), cx))
                .child(crate::ui::sidebar::create_anchor(
                    "create-trigger:page",
                    button("create-menu", text("common-create-playlist"), cx),
                    window,
                    cx,
                ))
                .child(button("import-open", text("common-import"), cx)),
        )
        .child(shelf)
}

pub(super) fn render_account_pages(
    app: &mut SurcoApp,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let phone = crate::ui::mobile_layout();
    match &app.bridge.state.page {
        Page::Profile => {
            let profile = app.bridge.state.profile.clone();
            let art = app.cover(profile.picture.as_deref());
            let tint = profile
                .picture
                .as_deref()
                .and_then(|u| app.bridge.state.tints.get(u))
                .copied();
            let top_tracks = app.bridge.state.top_tracks();
            let summary = app.bridge.state.replay();
            let playlists = app.bridge.state.collection.playlists.clone();
            let following: Vec<(usize, ArtistRef)> = app
                .bridge
                .state
                .collection
                .artists()
                .map(|(index, artist)| (index, artist.clone()))
                .collect();
            let avatar = if f32::from(window.viewport_size().width) < 1280. {
                192.
            } else {
                232.
            };
            let stats = profile_stats(playlists.len(), following.len());

            let inset = if phone { 16. } else { 24. };
            let mut body = div().px(px(inset)).pb_10().flex().flex_col().gap_10();
            if phone {
                body = body.child(profile_phone_playlists(app, &profile, &playlists, cx));
            }

            if !summary.top_artists.is_empty() {
                let mut shelf = div().flex().flex_wrap().gap_3();
                for (index, ranked) in summary.top_artists.iter().enumerate() {
                    shelf = shelf.child(media_card(
                        format!("replay-artist:{index}"),
                        ranked.track.artist.clone(),
                        text("common-artist"),
                        ranked.track.artwork_url.as_deref(),
                        true,
                        app,
                        cx,
                    ));
                }
                body = body
                    .child(profile_heading("desktop-profile-top-artists", true))
                    .child(shelf);
            }

            if !top_tracks.is_empty() {
                let rows_data: Vec<(usize, surco_core::Track)> =
                    top_tracks.iter().take(4).cloned().enumerate().collect();
                let table = Table {
                    row: "top-track",
                    cover: true,
                    index: true,
                    header: true,
                    sortable: false,
                    albums: true,
                    dates: false,
                };
                body = body
                    .child(profile_heading("desktop-profile-top-tracks", true))
                    .child(track_table(
                        app,
                        None,
                        &rows_data,
                        table,
                        0.,
                        width - 48.,
                        cx,
                    ));
            }

            if !phone && !playlists.is_empty() {
                let mut shelf = div().flex().flex_wrap().gap_3();
                for (index, playlist) in playlists.iter().enumerate() {
                    let art_url = playlist
                        .picture
                        .as_deref()
                        .or_else(|| playlist.cover().map(String::as_str));
                    shelf = shelf.child(media_card(
                        format!("playlist:{index}"),
                        playlist.name.clone(),
                        localized!("desktop-profile-by", name = profile.shown()),
                        art_url,
                        false,
                        app,
                        cx,
                    ));
                }
                body = body
                    .child(profile_heading("desktop-profile-public-playlists", false))
                    .child(shelf);
            }

            if !following.is_empty() {
                let mut shelf = div().flex().flex_wrap().gap_3();
                for (index, artist) in following.iter() {
                    shelf = shelf.child(media_card(
                        format!("kept:{index}"),
                        artist.name.clone(),
                        text("common-artist"),
                        artist.artwork_url.as_deref(),
                        true,
                        app,
                        cx,
                    ));
                }
                body = body
                    .child(profile_heading("desktop-profile-following-section", false))
                    .child(shelf);
            }

            if phone {
                let header = profile_phone_header(app, &profile, tint, art, stats, cx);
                return div().flex().flex_col().child(header).child(body);
            }

            // Spotify's 232px band behind the action bar: the picture's tint fading into the page.
            let band =
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(div().absolute().top_0().left_0().right_0().h(px(232.)).bg(
                        linear_gradient(
                            180.,
                            linear_color_stop(wash(tint, 0x00000099), 0.),
                            linear_color_stop(rgb(BG_SURFACE), 1.),
                        ),
                    ))
                    .child(
                        div()
                            .px_6()
                            .py_6()
                            .flex()
                            .items_center()
                            .gap_6()
                            .children(menu::trigger(&app.bridge.state, cx)),
                    )
                    .child(body);

            div()
                .flex()
                .flex_col()
                .child(profile_hero(&profile, tint, art, avatar, stats, cx))
                .child(band)
        }
        Page::News => {
            let news = app.bridge.state.collection.news.clone();
            let update_card = app
                .bridge
                .state
                .update
                .as_ref()
                .map(|rel| render_update_card(&app.bridge.state, rel, phone, cx));
            let import_card = render_import_card(&app.bridge.state, phone, cx);
            let music_state = window.use_keyed_state("news-filter-music", cx, |_, _| false);
            let music_on = *music_state.read(cx);
            let mut view = div().flex().flex_col();

            let patches = if phone {
                div()
                    .id("news-patches")
                    .min_h(px(40.))
                    .px_2()
                    .flex()
                    .items_center()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_SECONDARY))
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(
                            UiAction::Clicked {
                                id: "patches".into(),
                            },
                            cx,
                        );
                    }))
                    .child(text("common-patches"))
            } else {
                div()
                    .id("news-patches")
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_SECONDARY))
                    .cursor_pointer()
                    .hover(|s| s.text_color(rgb(TEXT_PRIMARY)).underline())
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(
                            UiAction::Clicked {
                                id: "patches".into(),
                            },
                            cx,
                        );
                    }))
                    .child(text("common-patches"))
            };

            let header = if phone {
                div()
                    .mb_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("mobile-news-back")
                            .text()
                            .size(px(TOUCH_TARGET))
                            .p_0()
                            .rounded_full()
                            .accessibility_label(text("common-back"))
                            .child(glyph("chevron-left", 20., TEXT_PRIMARY))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: "back".into() }, cx);
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .child(text("desktop-news")),
                    )
                    .child(patches)
            } else {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(32.))
                            .font_weight(FontWeight::BOLD)
                            .child(text("desktop-news")),
                    )
                    .child(patches)
            };

            if phone {
                view = view
                    .child(header)
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT_SECONDARY))
                            .child(text("desktop-news-subtitle")),
                    )
                    .when_some(update_card, |view, card| {
                        view.child(div().mt_4().child(card))
                    })
                    .when_some(import_card, |view, card| {
                        view.child(div().mt_4().child(card))
                    });
            } else {
                view = view.children(update_card).children(import_card).child(header).child(
                    div()
                        .mt_1()
                        .text_base()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(text("desktop-news-subtitle")),
                );
            }

            view = view.child(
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
                    div()
                        .mt(px(if phone { 32. } else { 64. }))
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .max_w(px(640.))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_4()
                                .text_center()
                                .child(
                                    div()
                                        .text_size(px(if phone { 22. } else { 32. }))
                                        .font_weight(FontWeight::BOLD)
                                        .child(text("desktop-news-empty-title")),
                                )
                                .child(
                                    div()
                                        .text_base()
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .child(text("desktop-news-empty-detail")),
                                ),
                        ),
                );
            }

            for (section_fresh, heading) in
                [(true, "desktop-news-new"), (false, "desktop-news-earlier")]
            {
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
                    let play_button = div()
                        .id(SharedString::from(format!("news-play:{index}")))
                        .size(px(if phone { 36. } else { 32. }))
                        .rounded_full()
                        .bg(rgb(0xFFFFFF))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.dispatch(
                                UiAction::Clicked {
                                    id: format!("tile-play:news:{index}"),
                                },
                                cx,
                            );
                        }))
                        .child(glyph("play", 14., 0x000000));
                    list = list.child(
                        div()
                            .id(row.clone())
                            .group(row.clone())
                            .flex()
                            .items_center()
                            .when(phone, |d| d.gap_3().px_0().py_3())
                            .when(!phone, |d| {
                                d.gap_6()
                                    .px_4()
                                    .py_4()
                                    .rounded(px(8.))
                                    .hover(|s| s.bg(rgba(0xFFFFFF1A)))
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: format!("news:{index}"),
                                    },
                                    cx,
                                );
                            }))
                            .child(
                                cover(art, px(if phone { 64. } else { 112. }))
                                    .when(!phone, |c| c.shadow_lg()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(TEXT_SECONDARY))
                                            .truncate()
                                            .child(kind),
                                    )
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(TEXT_PRIMARY))
                                            .truncate()
                                            .when(!phone, |d| d.hover(|s| s.underline()))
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
                            .child(if phone {
                                div().flex_shrink_0().child(play_button)
                            } else {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_8()
                                    .opacity(0.)
                                    .group_hover(row.clone(), |s| s.opacity(1.))
                                    .child(play_button)
                            }),
                    );
                }
                view = view.child(list);
            }
            view
        }
        Page::Patches => {
            let patches = app.bridge.state.patches.clone();
            let mut view = div().flex().flex_col().gap_3().child(
                div()
                    .text_2xl()
                    .font_family(DISPLAY_FONT)
                    .child(text("common-patches")),
            );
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

/// The bell's card for an import that finished while hidden: what came in, what did not, and
/// the way back to its result.
fn render_import_card(state: &State, phone: bool, cx: &mut Context<SurcoApp>) -> Option<Div> {
    let surco_engine::state::ImportStep::Done { created, missed, .. } = state.import_report.as_ref()?
    else {
        return None;
    };
    let songs: usize = created.iter().map(|(_, _, count)| count).sum();
    let open = div()
        .id("import-report")
        .h(px(36.))
        .px_4()
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(0xFFFFFF))
        .hover(|s| s.bg(rgb(0xE8E8E8)))
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x000000))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "import-report".into(),
                },
                cx,
            );
        }))
        .child(text("desktop-import-report-open"));
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xFFFFFF))
                .child(text("desktop-import-report-title")),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgba(0xFFFFFFB3))
                .child(localized!(
                    "desktop-import-report-detail",
                    songs = songs,
                    missed = missed.len()
                )),
        );
    Some(
        div()
            .mb(px(if phone { 16. } else { 32. }))
            .p_4()
            .rounded(px(12.))
            .bg(rgb(0x2B2350))
            .border_l(px(4.))
            .border_color(rgb(if missed.is_empty() { 0xC9F56C } else { 0xF99498 }))
            .flex()
            .when(phone, |d| d.flex_col().gap_3())
            .when(!phone, |d| d.items_center().gap_4())
            .child(words)
            .child(open),
    )
}

fn render_update_card(
    state: &State,
    rel: &Release,
    phone: bool,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let version = rel.version.as_str();
    let (heading, subtitle, action, progress): (
        String,
        String,
        Option<(&'static str, &'static str)>,
        Option<f32>,
    ) = match &state.updating {
        Updating::Idle => (
            text("desktop-update-available").to_owned(),
            localized!(
                "desktop-update-current",
                version = version,
                current = env!("CARGO_PKG_VERSION")
            ),
            Some((
                "update-get",
                text(if rel.program.is_some() {
                    "desktop-update"
                } else {
                    "desktop-download"
                }),
            )),
            None,
        ),
        Updating::Fetching(done) if *done >= 1.0 => (
            localized!("desktop-update-installing", version = version),
            text("desktop-update-moment").to_owned(),
            None,
            Some(1.0),
        ),
        Updating::Fetching(done) => (
            localized!("desktop-update-downloading", version = version),
            text("desktop-update-keep-listening").to_owned(),
            None,
            Some(done.clamp(0.0, 1.0)),
        ),
        Updating::Ready => (
            localized!("desktop-update-ready", version = version),
            text("desktop-update-restart-detail").to_owned(),
            Some(("update-restart", text("desktop-restart-now"))),
            None,
        ),
        Updating::Failed(why) => (
            text("desktop-update-failed").to_owned(),
            why.clone(),
            Some(("update-get", text("common-retry"))),
            None,
        ),
    };

    let primary_pill = |(id, label): (&'static str, &'static str), full_width: bool| {
        div()
            .id(id)
            .h(px(if full_width { 44. } else { 36. }))
            .when(full_width, |d| d.w_full())
            .px_4()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0xFFFFFF))
            .hover(|s| s.bg(rgb(0xE8E8E8)))
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(0x000000))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: id.into() }, cx);
            }))
            .child(label)
    };

    let url_pill = |id: SharedString, label: &'static str, url: String, full_width: bool| {
        div()
            .id(id)
            .h(px(if full_width { 40. } else { 32. }))
            .when(full_width, |d| d.w_full())
            .px_4()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0xFFFFFF24))
            .hover(|s| s.bg(rgba(0xFFFFFF36)))
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(0xFFFFFF))
            .cursor_pointer()
            .on_click(move |_, _, cx| cx.open_url(&url))
            .child(label)
    };

    let mut card = div()
        .mb(px(if phone { 16. } else { 32. }))
        .p_4()
        .rounded(px(12.))
        .bg(rgb(0x0D72EA))
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(
                    div()
                        .pt(px(2.))
                        .flex_shrink_0()
                        .child(glyph("info", 22., 0xFFFFFF)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .child(heading),
                        )
                        .child(div().text_sm().text_color(rgba(0xFFFFFFE0)).child(subtitle)),
                )
                .when(!phone, |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_shrink_0()
                            .child(url_pill(
                                "update-page".into(),
                                text("desktop-see-release"),
                                rel.page.clone(),
                                false,
                            ))
                            .when_some(action, |row, act| row.child(primary_pill(act, false))),
                    )
                }),
        );

    if let Some(done) = progress {
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .h(px(6.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(rgba(0xFFFFFF3D))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(rgb(0xFFFFFF))
                                .w(relative(done)),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xFFFFFFE0))
                        .child(localized!(
                            "common-percent",
                            percent = format!("{:.0}", done * 100.0)
                        )),
                ),
        );
    }

    if !rel.notes.is_empty() {
        let mut notes = div().flex().flex_col().gap_1p5();
        for (index, note) in rel.notes.iter().enumerate() {
            match note {
                Note::Text(line) => {
                    notes = notes.child(
                        div()
                            .text_sm()
                            .text_color(rgba(0xFFFFFFCC))
                            .child(line.clone()),
                    );
                }
                Note::Picture(url) => {
                    notes = notes.child(div().flex().child(url_pill(
                        SharedString::from(format!("update-note-pic:{index}")),
                        text("desktop-see-release"),
                        url.clone(),
                        false,
                    )));
                }
                Note::Video(url) => {
                    notes = notes.child(div().flex().child(url_pill(
                        SharedString::from(format!("update-note-vid:{index}")),
                        text("common-watch-video"),
                        url.clone(),
                        false,
                    )));
                }
            }
        }
        card = card.child(notes);
    }

    if phone {
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .pt_1()
                .when_some(action, |col, act| col.child(primary_pill(act, true)))
                .child(url_pill(
                    "update-page".into(),
                    text("desktop-see-release"),
                    rel.page.clone(),
                    true,
                )),
        );
    }

    card
}

/// The tint of a picture's wash, or the fallback colour while it has none.
fn wash(tint: Option<surco_engine::Color>, fallback: u32) -> Rgba {
    tint.map_or(rgba(fallback), |c| {
        rgba(((u32::from(c.r)) << 24) | ((u32::from(c.g)) << 16) | ((u32::from(c.b)) << 8) | 0x99)
    })
}

/// The counts the hero lists under the name; a count of none is left out.
fn profile_stats(playlists: usize, following: usize) -> Vec<String> {
    let mut stats = Vec::new();
    if playlists > 0 {
        stats.push(localized!(
            "desktop-profile-public-count",
            count = playlists
        ));
    }
    if following > 0 {
        stats.push(localized!(
            "desktop-profile-following-count",
            count = following
        ));
    }
    stats
}

/// A section's title, with the note that it is only visible to this user where it is private.
fn profile_heading(key: &'static str, only_you: bool) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(section_heading(text(key)))
        .when(only_you, |d| {
            d.child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(text("desktop-profile-only-you")),
            )
        })
}

/// The profile's hero: its picture (opens the details), its name and its counts.
fn profile_hero(
    profile: &surco_engine::state::Profile,
    tint: Option<surco_engine::Color>,
    art: Option<std::sync::Arc<Image>>,
    avatar: f32,
    stats: Vec<String>,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let face = div()
        .id("profile-avatar")
        .group("profile-avatar")
        .relative()
        .size(px(avatar))
        .flex_shrink_0()
        .mr_6()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(0x333333))
        .shadow_2xl()
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "profile-edit".into(),
                },
                cx,
            );
        }))
        .child(match art {
            Some(image) => img(image)
                .size_full()
                .rounded_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(glyph("profile", avatar * 0.4, TEXT_SECONDARY))
                .into_any_element(),
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .bg(rgba(0x000000B3))
                .opacity(0.)
                .group_hover("profile-avatar", |s| s.opacity(1.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(glyph("pencil", 40., 0xFFFFFF))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(0xFFFFFF))
                        .child(text("desktop-choose-photo")),
                ),
        );

    let mut meta = div()
        .flex()
        .flex_wrap()
        .items_center()
        .text_sm()
        .text_color(rgb(TEXT_PRIMARY));
    for (index, stat) in stats.into_iter().enumerate() {
        if index > 0 {
            meta = meta.child(div().mx_1().child("•"));
        }
        meta = meta.child(stat);
    }

    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_sm()
                .text_color(rgb(TEXT_PRIMARY))
                .child(text("desktop-profile")),
        )
        .child(
            div()
                .id("profile-name-title")
                .cursor_pointer()
                .text_size(px(46.))
                .line_height(px(52.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .truncate()
                .hover(|s| s.underline())
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "profile-edit".into(),
                        },
                        cx,
                    );
                }))
                .child(profile.shown().to_owned()),
        )
        .child(meta);

    div()
        .w_full()
        .px_6()
        .pt_8()
        .pb_6()
        .bg(linear_gradient(
            180.,
            linear_color_stop(wash(tint, 0x3B3E44CC), 0.),
            linear_color_stop(rgb(BG_SURFACE), 1.),
        ))
        .flex()
        .items_end()
        .child(face)
        .child(info)
}

/// Spotify's phone profile header: the tint fading to black behind the back button, the identity and the actions.
fn profile_phone_header(
    app: &SurcoApp,
    profile: &surco_engine::state::Profile,
    tint: Option<surco_engine::Color>,
    art: Option<std::sync::Arc<Image>>,
    stats: Vec<String>,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let top = tint.map_or(0x535353, |c| {
        (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b)
    });
    let face = match art {
        Some(image) => img(image)
            .size(px(128.))
            .flex_shrink_0()
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(px(128.))
            .flex_shrink_0()
            .rounded_full()
            .bg(rgb(0x282828))
            .flex()
            .items_center()
            .justify_center()
            .child(glyph("profile", 56., TEXT_SECONDARY))
            .into_any_element(),
    };
    // Tapping the photo lifts it into the change-photo viewer, from where it sits.
    let face = div()
        .id("profile-page-photo")
        .size(px(128.))
        .flex_shrink_0()
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "profile-cover-menu".into(),
                },
                cx,
            );
        }))
        .child(face)
        .on_prepaint(|bounds, _, _| crate::ui::modals::remember_origin(bounds));
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(28.))
                .line_height(px(34.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .line_clamp(2)
                .child(profile.shown().to_owned()),
        )
        .when(!stats.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(13.))
                    .text_color(rgba(0xFFFFFFB3))
                    .child(stats.join(" • ")),
            )
        });
    let edit = div()
        .id("profile-edit-pill")
        .h(px(32.))
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(rgba(0xFFFFFF80))
        .cursor_pointer()
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(TEXT_PRIMARY))
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "profile-edit".into(),
                },
                cx,
            );
        }))
        .child(text("mobile-profile-edit"));
    // No profile share action exists yet, so the row has no share icon.
    let actions = div()
        .mt_6()
        .flex()
        .items_center()
        .gap_4()
        .child(edit)
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(phone_icon("profile-settings", "settings", "settings", cx))
                .children(menu::trigger(&app.bridge.state, cx)),
        );
    div()
        .relative()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .px_4()
        .pt(px(crate::safe_area().0 + 72.))
        .pb_4()
        .child(div().absolute().inset_0().bg(linear_gradient(
            180.,
            linear_color_stop(rgb(top), 0.),
            linear_color_stop(rgb(0x121212), 0.45),
        )))
        .child(div().absolute().top(px(4.)).left_0().child(detail_back(cx)))
        .child(div().flex().items_end().gap_4().child(face).child(info))
        .child(actions)
}

/// A phone's tappable glyph, the size of its touch target.
fn phone_icon(
    id: &'static str,
    icon: &'static str,
    action: &'static str,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(TOUCH_TARGET))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.into() }, cx);
        }))
        .child(glyph(icon, 24., TEXT_PRIMARY))
}

/// The phone profile's playlists: each opens, and its "..." has the library's menu for it.
fn profile_phone_playlists(
    app: &mut SurcoApp,
    profile: &surco_engine::state::Profile,
    playlists: &[surco_engine::state::Playlist],
    cx: &mut Context<SurcoApp>,
) -> Div {
    let mut rows = div().flex().flex_col();
    for (index, list) in playlists.iter().enumerate() {
        let art_url = list
            .picture
            .as_deref()
            .or_else(|| list.cover().map(String::as_str));
        let art = app.cover(art_url);
        let open = format!("playlist:{index}");
        let key = format!("playlist:{}", list.id);
        let id = list.id;
        let subtitle = format!(
            "{} • {}",
            localized!("common-songs", count = list.tracks.len()),
            profile.shown()
        );
        rows = rows.child(
            div()
                .id(SharedString::from(open.clone()))
                .flex()
                .items_center()
                .gap_3()
                .py_2()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: open.clone().into(),
                        },
                        cx,
                    );
                }))
                .child(cover(art, px(56.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(16.))
                                .text_color(rgb(TEXT_PRIMARY))
                                .truncate()
                                .child(list.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(TEXT_SECONDARY))
                                .truncate()
                                .child(subtitle),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("profile-playlist-more:{index}")))
                        .size(px(TOUCH_TARGET))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, event: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            let items = crate::ui::sidebar::playlist_menu(&app.bridge.state, id);
                            crate::ui::menu::open_context(
                                app,
                                key.clone().into(),
                                event.position(),
                                items,
                                window,
                                cx,
                            );
                        }))
                        .child(glyph("more", 20., TEXT_SECONDARY)),
                ),
        );
    }
    let heading = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .child(text("desktop-playlists")),
        )
        .child(
            div()
                .id("profile-manage")
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "mobile-library".into(),
                        },
                        cx,
                    );
                }))
                .child(glyph("pencil", 16., TEXT_PRIMARY))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(text("mobile-profile-manage")),
                ),
        );
    div().flex().flex_col().gap_3().child(heading).child(rows)
}
