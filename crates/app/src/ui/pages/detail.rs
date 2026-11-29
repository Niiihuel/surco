use gpui_kit::{component::{input::Input, Selectable}, prelude::*, *};
use surco_engine::state::{large_cover, Entry, MixKind, Page};

use crate::host::SurcoApp;
use crate::theme::{ACCENT, BG_ELEVATED, DISPLAY_FONT, PANEL_RADIUS, TEXT_MUTED, TEXT_SECONDARY};
use crate::ui::{button, cover, primary_button, text};

use super::{is_current_track, media_card, section_heading, track_row};

pub(super) fn render_catalog(
    app: &mut SurcoApp,
    _window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let page = app.bridge.state.page.clone();
    match page {
        Page::Artist(artist) => {
            let art = app.cover(artist.artwork_url.as_deref().map(large_cover).as_deref())
                .or_else(|| app.cover(artist.artwork_url.as_deref()));
            let kept = app.bridge.state.keeps_page();

            let mut view = div().flex().flex_col().gap_4().child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .p_4()
                    .rounded(px(PANEL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(div().rounded_full().overflow_hidden().child(cover(art, px(120.))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(text("common-artists")))
                            .child(div().text_2xl().font_family(DISPLAY_FONT).truncate().child(artist.name.clone()))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(primary_button("page-play", format!("▶ {}", text("common-play")), cx))
                                    .child(button("page-shuffle", text("desktop-shuffle-on"), cx))
                                    .child(button("keep", if kept { "Following ✓" } else { "Follow" }, cx)),
                            ),
                    ),
            );

            if !artist.songs.is_empty() {
                let mut rows = div().flex().flex_col().gap_0p5();
                for (index, track) in artist.songs.iter().enumerate() {
                    let t_art = app.cover(track.artwork_url.as_deref());
                    let cur = is_current_track(&app.bridge.state, &track.id);
                    let liked = app.bridge.state.is_liked(&track.id);
                    let saved = app.bridge.state.is_saved(&track.id);
                    rows = rows.child(track_row(
                        format!("page-track:{index}"),
                        index,
                        track,
                        t_art,
                        cur,
                        liked,
                        saved,
                        true,
                        false,
                        cx,
                    ));
                }
                view = view.child(section_heading("Popular")).child(rows);
            }

            if !artist.albums.is_empty() {
                let mut shelf = div().flex().flex_wrap().gap_3();
                for (index, album) in artist.albums.iter().enumerate() {
                    let a_art = app.cover(album.artwork_url.as_deref());
                    shelf = shelf.child(media_card(
                        format!("artist-album:{index}"),
                        album.title.clone(),
                        if album.year.is_empty() {
                            album.artist.clone().unwrap_or_default()
                        } else {
                            album.year.clone()
                        },
                        a_art,
                        false,
                        cx,
                    ));
                }
                view = view.child(section_heading(text("common-albums"))).child(shelf);
            }

            view
        }
        Page::Album(album) => {
            let art = app.cover(album.artwork_url.as_deref().map(large_cover).as_deref())
                .or_else(|| app.cover(album.artwork_url.as_deref()));
            let kept = app.bridge.state.keeps_page();
            let downloaded = app.bridge.state.page_downloaded().unwrap_or(false);

            let view = div().flex().flex_col().gap_4().child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .p_4()
                    .rounded(px(PANEL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(cover(art, px(128.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(text("common-albums")))
                            .child(div().text_2xl().font_family(DISPLAY_FONT).truncate().child(album.title.clone()))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(TEXT_SECONDARY))
                                    .child(format!(
                                        "{} · {} tracks",
                                        album.artist,
                                        album.tracks.len()
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .pt_2()
                                    .child(primary_button("page-play", format!("▶ {}", text("common-play")), cx))
                                    .child(button("page-shuffle", text("desktop-shuffle-on"), cx))
                                    .child(button("keep", if kept { "Saved ✓" } else { "Save album" }, cx))
                                    .child(button("page-download", if downloaded { "Downloaded ✓" } else { text("common-downloads") }, cx)),
                            ),
                    ),
            );

            let mut rows = div().flex().flex_col().gap_0p5();
            for (index, track) in album.tracks.iter().enumerate() {
                let t_art = app.cover(track.artwork_url.as_deref());
                let cur = is_current_track(&app.bridge.state, &track.id);
                let liked = app.bridge.state.is_liked(&track.id);
                let saved = app.bridge.state.is_saved(&track.id);
                rows = rows.child(track_row(
                    format!("page-track:{index}"),
                    index,
                    track,
                    t_art,
                    cur,
                    liked,
                    saved,
                    false,
                    false,
                    cx,
                ));
            }
            view.child(rows)
        }
        Page::Song(track) => {
            let art = app.cover(track.artwork_url.as_deref().map(large_cover).as_deref())
                .or_else(|| app.cover(track.artwork_url.as_deref()));
            let liked = app.bridge.state.is_liked(&track.id);
            let saved = app.bridge.state.is_saved(&track.id);
            div()
                .flex()
                .flex_col()
                .gap_4()
                .p_4()
                .rounded(px(PANEL_RADIUS))
                .bg(rgb(BG_ELEVATED))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .child(cover(art, px(140.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(div().text_2xl().font_family(DISPLAY_FONT).truncate().child(track.title.clone()))
                                .child(div().text_base().text_color(rgb(TEXT_SECONDARY)).child(track.artist.clone()))
                                .children(track.album.clone().map(|a| div().text_sm().text_color(rgb(TEXT_MUTED)).child(a)))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .pt_2()
                                        .child(primary_button("page-play", format!("▶ {}", text("common-play")), cx))
                                        .child(button("do:like:page-track:0", if liked { "♥ Liked" } else { "♡ Like" }, cx))
                                        .child(button("do:queue:page-track:0", "Add to queue", cx))
                                        .child(button(if saved { "do:unsave:page-track:0" } else { "do:save:page-track:0" }, if saved { "Downloaded ✓" } else { "Download" }, cx))
                                        .child(button("do:artist:page-track:0", "Open artist", cx)),
                                ),
                        ),
                )
        }
        Page::Mix(mix) => {
            let title = match &mix.kind {
                MixKind::Moment => "Daily Mix".to_owned(),
                MixKind::Artist(seed) => format!("Mix · {}", seed.artist),
                MixKind::Repeat => "On Repeat".to_owned(),
            };
            let art = app.cover(mix.tracks.first().and_then(|t| t.artwork_url.as_deref()));
            let view = div().flex().flex_col().gap_4().child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .p_4()
                    .rounded(px(PANEL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(cover(art, px(112.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_2xl().font_family(DISPLAY_FONT).child(title))
                            .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(format!("{} tracks", mix.tracks.len())))
                            .child(
                                div().flex().gap_2()
                                    .child(primary_button("page-play", format!("▶ {}", text("common-play")), cx))
                                    .child(button("page-shuffle", text("desktop-shuffle-on"), cx)),
                            ),
                    ),
            );
            let mut rows = div().flex().flex_col().gap_0p5();
            for (index, track) in mix.tracks.iter().enumerate() {
                let t_art = app.cover(track.artwork_url.as_deref());
                let cur = is_current_track(&app.bridge.state, &track.id);
                let liked = app.bridge.state.is_liked(&track.id);
                let saved = app.bridge.state.is_saved(&track.id);
                rows = rows.child(track_row(
                    format!("page-track:{index}"),
                    index,
                    track,
                    t_art,
                    cur,
                    liked,
                    saved,
                    true,
                    false,
                    cx,
                ));
            }
            view.child(rows)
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

    let playlist_id = match page {
        Page::Playlist(id) => Some(id),
        _ => None,
    };
    let (title, picture_key) = match &page {
        Page::Liked => (text("common-liked-songs").to_owned(), None),
        Page::Downloads => (text("common-downloads").to_owned(), None),
        Page::Playlist(id) => {
            let pl = app.bridge.state.collection.playlist(*id);
            (
                pl.map(|p| p.name.clone()).unwrap_or_else(|| text("common-playlist").to_owned()),
                pl.and_then(|p| p.picture.clone().or_else(|| p.cover().cloned())),
            )
        }
        _ => (String::new(), None),
    };

    let rows_data: Vec<(usize, surco_core::Track)> = app
        .bridge
        .state
        .page_rows()
        .into_iter()
        .map(|(i, t)| (i, t.clone()))
        .collect();
    let header_art = app.cover(picture_key.as_deref()).or_else(|| {
        rows_data
            .first()
            .and_then(|(_, t)| app.cover(t.artwork_url.as_deref()))
    });
    let downloaded = app.bridge.state.page_downloaded().unwrap_or(false);
    let page_search = app.bridge.state.page_search.clone();
    let search_input = app.text_input("page-query", &page_search, "Filter tracks…", window, cx);
    let active_sort = app.bridge.state.page_sort.as_ref().map(|s| s.key.clone());

    let mut actions = div()
        .flex()
        .flex_wrap()
        .gap_2()
        .pt_2()
        .child(primary_button("page-play", format!("▶ {}", text("common-play")), cx))
        .child(button("page-shuffle", text("desktop-shuffle-on"), cx))
        .child(button("page-download", if downloaded { "Downloaded ✓" } else { text("common-downloads") }, cx));

    if let Some(_id) = playlist_id {
        actions = actions
            .child(button("playlist-picture", "Cover", cx))
            .child(button("playlist-share", "Share", cx))
            .child(button("playlist-export", "Export", cx))
            .child(button("playlist-delete", "Delete", cx));
    }

    let sorts = [
        ("own", "Custom"),
        ("title", "Title"),
        ("artist", "Artist"),
        ("album", "Album"),
        ("duration", "Duration"),
    ];

    let mut view = div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .p_4()
                .rounded(px(PANEL_RADIUS))
                .bg(rgb(BG_ELEVATED))
                .child(cover(header_art, px(120.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_2xl().font_family(DISPLAY_FONT).truncate().child(title))
                        .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(format!("{} tracks", rows_data.len())))
                        .child(actions),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w(px(240.)).child(Input::new(&search_input)))
                .children(sorts.into_iter().map(|(key, label)| {
                    let is_active = match &active_sort {
                        None => key == "own",
                        Some(k) => k == key,
                    };
                    let btn = button(format!("page-sort:{key}"), label, cx);
                    if is_active { btn.selected(true) } else { btn }
                })),
        );

    if rows_data.is_empty() {
        view = view.child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(text("desktop-nothing-yet")));
    } else {
        let mut list = div().flex().flex_col().gap_0p5();
        for (orig_index, track) in &rows_data {
            let t_art = app.cover(track.artwork_url.as_deref());
            let cur = is_current_track(&app.bridge.state, &track.id);
            let liked = app.bridge.state.is_liked(&track.id);
            let saved = app.bridge.state.is_saved(&track.id);
            list = list.child(track_row(
                format!("page-track:{orig_index}"),
                *orig_index,
                track,
                t_art,
                cur,
                liked,
                saved,
                true,
                playlist_id.is_some(),
                cx,
            ));
        }
        view = view.child(list);
    }

    // Playlist suggestions
    if playlist_id.is_some() {
        let suggestions: Vec<surco_core::Track> =
            app.bridge.state.suggestions().into_iter().cloned().collect();
        if !suggestions.is_empty() {
            let mut sug = div().flex().flex_col().gap_1();
            for (index, track) in suggestions.iter().take(10).enumerate() {
                let t_art = app.cover(track.artwork_url.as_deref());
                sug = sug.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_2()
                        .py_1()
                        .child(cover(t_art, px(36.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().truncate().child(track.title.clone()))
                                .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).truncate().child(track.artist.clone())),
                        )
                        .child(button(format!("suggested-add:{index}"), "Add", cx)),
                );
            }
            view = view
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(section_heading(text("common-recommended")))
                        .child(button("suggested", "Refresh", cx)),
                )
                .child(sug);
        }
    }

    view
}

fn render_library_overview(app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    let playlists = app.bridge.state.collection.playlists.clone();
    let kept = app.bridge.state.collection.kept.clone();
    let mut shelf = div().flex().flex_wrap().gap_3();
    for (index, playlist) in playlists.iter().enumerate() {
        let art = app.cover(playlist.picture.as_deref().or_else(|| playlist.cover().map(String::as_str)));
        shelf = shelf.child(media_card(
            format!("playlist:{index}"),
            playlist.name.clone(),
            format!("{} tracks", playlist.tracks.len()),
            art,
            false,
            cx,
        ));
    }
    for (index, entry) in kept.iter().enumerate() {
        let art = app.cover(entry.artwork().as_deref());
        let is_artist = matches!(entry, Entry::Artist(_));
        shelf = shelf.child(media_card(
            format!("kept:{index}"),
            entry.title().to_owned(),
            if is_artist { text("common-artists") } else { text("common-albums") },
            art,
            is_artist,
            cx,
        ));
    }
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(div().text_2xl().font_family(DISPLAY_FONT).child(text("common-library")))
        .child(
            div().flex().gap_2()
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
    match &app.bridge.state.page {
        Page::Profile => {
            let profile = app.bridge.state.profile.clone();
            let draft = app.bridge.state.profile_draft.clone();
            let art = app.cover(profile.picture.as_deref());
            let top_tracks = app.bridge.state.top_tracks();
            let summary = app.bridge.state.replay();

            let mut view = div().flex().flex_col().gap_4().child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .p_4()
                    .rounded(px(PANEL_RADIUS))
                    .bg(rgb(BG_ELEVATED))
                    .child(div().rounded_full().overflow_hidden().child(cover(art, px(96.))))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_xs().text_color(rgb(TEXT_SECONDARY)).child(text("desktop-profile")))
                            .child(if let Some(name_draft) = draft {
                                let input = app.text_input("profile-name", &name_draft, "Display name", window, cx);
                                div().flex().items_center().gap_2()
                                    .child(div().w(px(220.)).child(Input::new(&input)))
                                    .child(primary_button("profile-save", "Save", cx))
                                    .child(button("profile-cancel", text("common-cancel"), cx))
                            } else {
                                div().flex().items_center().gap_3()
                                    .child(div().text_2xl().font_family(DISPLAY_FONT).child(profile.shown().to_owned()))
                                    .child(button("profile-edit", "Edit name", cx))
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(button("profile-picture", "Change photo", cx))
                                    .when(profile.picture.is_some(), |d| d.child(button("profile-picture-remove", "Remove photo", cx)))
                                    .child(button("replay", format!("Replay · {} min", summary.minutes), cx))
                                    .child(button("account-handoff", "Transfer account (LAN)", cx)),
                            ),
                    ),
            );

            if !top_tracks.is_empty() {
                let mut rows = div().flex().flex_col().gap_0p5();
                for (index, track) in top_tracks.iter().take(10).enumerate() {
                    let t_art = app.cover(track.artwork_url.as_deref());
                    let cur = is_current_track(&app.bridge.state, &track.id);
                    let liked = app.bridge.state.is_liked(&track.id);
                    let saved = app.bridge.state.is_saved(&track.id);
                    rows = rows.child(track_row(
                        format!("top-track:{index}"),
                        index,
                        track,
                        t_art,
                        cur,
                        liked,
                        saved,
                        true,
                        false,
                        cx,
                    ));
                }
                view = view.child(section_heading("Most played")).child(rows);
            }

            view
        }
        Page::News => {
            let news = app.bridge.state.collection.news.clone();
            let update = app.bridge.state.update.clone();
            let mut view = div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_2xl().font_family(DISPLAY_FONT).child(text("desktop-news")))
                        .child(button("patches", text("common-patches"), cx)),
                );

            if let Some(rel) = update {
                view = view.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .p_3()
                        .rounded(px(PANEL_RADIUS))
                        .bg(rgb(BG_ELEVATED))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgb(ACCENT)).child(format!("Surco {} available", rel.version)))
                        .child(primary_button("update-get", "Install update", cx)),
                );
            }

            if news.is_empty() {
                view = view.child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child("No new releases from followed artists yet."));
            } else {
                let mut shelf = div().flex().flex_wrap().gap_3();
                for (index, (album, _fresh)) in news.iter().enumerate() {
                    let art = app.cover(album.artwork_url.as_deref());
                    shelf = shelf.child(media_card(
                        format!("news:{index}"),
                        album.title.clone(),
                        album.artist.clone().unwrap_or_default(),
                        art,
                        false,
                        cx,
                    ));
                }
                view = view.child(shelf);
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
                None => view = view.child("Loading release notes…"),
                Some(Err(err)) => {
                    view = view
                        .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(err))
                        .child(button("patches-retry", "Retry", cx));
                }
                Some(Ok(list)) => {
                    for patch in list {
                        let body = patch.notes.iter().filter_map(|n| match n {
                            surco_engine::update::Note::Text(t) => Some(t.as_str()),
                            surco_engine::update::Note::Picture(_) | surco_engine::update::Note::Video(_) => None,
                        }).collect::<Vec<_>>().join("\n");
                        view = view.child(
                            div()
                                .p_3()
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
