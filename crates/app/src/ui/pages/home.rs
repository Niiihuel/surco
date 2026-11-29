use std::time::Instant;

use chrono::Timelike;
use gpui_kit::{prelude::*, *};
use surco_engine::state::{greeting, MixKind};
use surco_engine::UiAction;

use crate::host::SurcoApp;
use crate::theme::{ACCENT, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, DISPLAY_FONT, PANEL_RADIUS, TEXT_SECONDARY};
use crate::ui::{button, cover, text};

use super::{media_card, section_heading};

pub(super) fn render(app: &mut SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    let now = Instant::now();
    let wash = app.bridge.state.home_wash(now);
    let wash_rgba = ((u32::from(wash.r)) << 24)
        | ((u32::from(wash.g)) << 16)
        | ((u32::from(wash.b)) << 8)
        | u32::from(wash.a.min(64));

    let hour = chrono::Local::now().hour();
    let greet = greeting(hour);
    let name = app.bridge.state.profile.name.trim().to_owned();
    let headline = if name.is_empty() {
        greet.to_owned()
    } else {
        format!("{greet}, {name}")
    };

    let recent: Vec<_> = app
        .bridge
        .state
        .collection
        .recent
        .iter()
        .take(8)
        .enumerate()
        .map(|(i, e)| (i, e.title().to_owned(), e.artwork().clone()))
        .collect();
    let mixes = app.bridge.state.mixes();
    let recent_picks = app.bridge.state.recent_picks.clone();
    let picked_artists = app.bridge.state.picked_artists.clone();
    let picked_albums = app.bridge.state.picked_albums.clone();
    let fans_of = app.bridge.state.fans_of.clone();
    let more_of = app.bridge.state.more_of.clone();
    let has_plays = !app.bridge.state.collection.plays.is_empty();

    let mut page = div().flex().flex_col().gap_5();

    // Header banner with subtle cover-derived ambient wash
    let mut header = div()
        .flex()
        .items_center()
        .justify_between()
        .p_4()
        .rounded(px(PANEL_RADIUS))
        .bg(if wash.a > 0 { rgba(wash_rgba) } else { rgba(0x181818ff) })
        .child(div().text_2xl().font_family(DISPLAY_FONT).child(headline));
    if has_plays {
        header = header.child(button("replay", "Replay", cx));
    }
    page = page.child(header);

    // Quick-access recent grid (2-column compact tiles)
    if !recent.is_empty() {
        let mut grid = div().flex().flex_wrap().gap_2();
        for (index, title, artwork) in recent {
            let art = app.cover(artwork.as_deref());
            let open_id = format!("recent:{index}");
            let play_id = format!("tile-play:recent:{index}");
            grid = grid.child(
                div()
                    .w(px(240.))
                    .h(px(56.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .pr_2()
                    .rounded(px(CONTROL_RADIUS))
                    .overflow_hidden()
                    .bg(rgb(BG_ELEVATED))
                    .hover(|s| s.bg(rgb(BG_HOVER)))
                    .child(
                        div()
                            .id(SharedString::from(format!("quick-open:{index}")))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.dispatch(UiAction::Clicked { id: open_id.clone() }, cx);
                            }))
                            .child(cover(art, px(56.)))
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(title)),
                    )
                    .child(button(play_id, "▶", cx)),
            );
        }
        page = page.child(grid);
    }

    // Made-for-you mixes shelf
    if !mixes.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, mix) in mixes.iter().enumerate() {
            let (title, subtitle) = match &mix.kind {
                MixKind::Moment => (greet.to_owned(), format!("{} tracks", mix.tracks.len())),
                MixKind::Artist(seed) => (format!("Mix · {}", seed.artist), seed.title.clone()),
                MixKind::Repeat => ("On Repeat".to_owned(), format!("{} tracks", mix.tracks.len())),
            };
            let art = app.cover(mix.tracks.first().and_then(|t| t.artwork_url.as_deref()));
            shelf = shelf.child(media_card(format!("made:{index}"), title, subtitle, art, false, cx));
        }
        page = page
            .child(section_heading(text("common-recommended")))
            .child(shelf);
    }

    // Recent picks (tracks)
    if !recent_picks.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, track) in recent_picks.iter().take(8).enumerate() {
            let art = app.cover(track.artwork_url.as_deref());
            shelf = shelf.child(media_card(
                format!("today:{index}"),
                track.title.clone(),
                track.artist.clone(),
                art,
                false,
                cx,
            ));
        }
        page = page.child(section_heading("Quick picks")).child(shelf);
    }

    // Picked artists
    if !picked_artists.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, artist) in picked_artists.iter().take(8).enumerate() {
            let art = app.cover(artist.artwork_url.as_deref());
            shelf = shelf.child(media_card(
                format!("home-artist:{index}"),
                artist.name.clone(),
                text("common-artists"),
                art,
                true,
                cx,
            ));
        }
        page = page.child(section_heading(text("common-artists"))).child(shelf);
    }

    // Picked albums
    if !picked_albums.is_empty() {
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, album) in picked_albums.iter().take(8).enumerate() {
            let art = app.cover(album.artwork_url.as_deref());
            shelf = shelf.child(media_card(
                format!("home-album:{index}"),
                album.title.clone(),
                album.artist.clone().unwrap_or_default(),
                art,
                false,
                cx,
            ));
        }
        page = page.child(section_heading(text("common-albums"))).child(shelf);
    }

    // More of top artist
    if let Some((artist, albums)) = more_of {
        if !albums.is_empty() {
            let mut shelf = div().flex().flex_wrap().gap_3();
            for (index, album) in albums.iter().take(6).enumerate() {
                let art = app.cover(album.artwork_url.as_deref());
                shelf = shelf.child(media_card(
                    format!("more-of:{index}"),
                    album.title.clone(),
                    album.artist.clone().unwrap_or_default(),
                    art,
                    false,
                    cx,
                ));
            }
            page = page
                .child(section_heading(format!("More from {}", artist.name)))
                .child(shelf);
        }
    }

    // Fans of shelves
    for (group_idx, (artist, albums)) in fans_of.into_iter().take(2).enumerate() {
        if albums.is_empty() {
            continue;
        }
        let mut shelf = div().flex().flex_wrap().gap_3();
        for (index, album) in albums.iter().take(6).enumerate() {
            let art = app.cover(album.artwork_url.as_deref());
            shelf = shelf.child(media_card(
                format!("fans-of:{group_idx}:{index}"),
                album.title.clone(),
                album.artist.clone().unwrap_or_default(),
                art,
                false,
                cx,
            ));
        }
        page = page
            .child(section_heading(format!("For fans of {}", artist.name)))
            .child(shelf);
    }

    if app.bridge.state.collection.recent.is_empty()
        && app.bridge.state.recent_picks.is_empty()
        && app.bridge.state.picked_artists.is_empty()
    {
        page = page.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_5()
                .rounded(px(PANEL_RADIUS))
                .bg(rgb(BG_ELEVATED))
                .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(rgb(ACCENT)).child("Start listening"))
                .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child("Search for any song, artist, or album above — or import a playlist from Spotify, Apple Music, or YouTube Music."))
                .child(div().flex().gap_2().pt_2()
                    .child(button("browse", text("common-search"), cx))
                    .child(button("import-open", text("common-import"), cx))),
        );
    }

    page
}
