//! The desktop destination for an already loaded shelf.

use std::sync::Arc;

use gpui_kit::{prelude::*, *};
use surco_core::Track;
use surco_engine::{
    i18n,
    state::{MixKind, Section, SectionItems, SectionKind},
    UiAction,
};

use crate::{
    host::SurcoApp,
    theme::{TEXT_PRIMARY, TEXT_SECONDARY},
    ui::text,
};

use super::{media_card, search::songs_list, section_heading};

pub(super) fn show_all(
    key: &str,
    app: &SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Option<Stateful<Div>> {
    let action = app.bridge.state.show_section_action(key)?;
    Some(
        div()
            .id(SharedString::from(format!("show-section:{key}")))
            .flex_shrink_0()
            .cursor_pointer()
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_SECONDARY))
            .hover(|style| style.underline().text_color(rgb(TEXT_PRIMARY)))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
            }))
            .child(match i18n::current() {
                i18n::Language::English => "Show all",
                i18n::Language::Spanish => "Mostrar todo",
            }),
    )
}

pub(super) fn preview_heading(
    title: impl Into<SharedString>,
    more: Option<&str>,
    app: &SurcoApp,
    cx: &mut Context<SurcoApp>,
) -> Div {
    div()
        .flex()
        .items_baseline()
        .justify_between()
        .gap_3()
        .child(section_heading(title))
        .when_some(more.and_then(|key| show_all(key, app, cx)), |row, link| {
            row.child(link)
        })
}

pub(super) fn discography_title() -> &'static str {
    match i18n::current() {
        i18n::Language::English => "Discography",
        i18n::Language::Spanish => "Discografía",
    }
}

pub(super) fn render(
    section: Arc<Section>,
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    use SectionKind::*;
    let title = match &section.kind {
        Mixes => text("desktop-your-mixes").into(),
        Radios => text("desktop-made-for-you").into(),
        Heard => text("desktop-listen-again").into(),
        Today => text("desktop-recommended-today").into(),
        FavoriteArtists => text("desktop-favorite-artists").into(),
        PickedArtists => text("desktop-artists-to-discover").into(),
        PickedAlbums => text("desktop-albums-for-you").into(),
        MoreOf(artist) => format!("{} {artist}", text("desktop-more-of")),
        FansOf(artist) => format!("{} {artist}", text("desktop-for-fans-of")),
        Discography(artist) => format!("{} · {artist}", discography_title()),
        SearchSongs => text("common-songs-heading").into(),
        SearchArtists => text("common-artists").into(),
        SearchAlbums => text("common-albums").into(),
    };
    let grid = div().flex().flex_wrap().gap_3();
    let grid = match &section.items {
        SectionItems::Albums(items) => grid.children(items.iter().map(|album| {
            let subtitle = if matches!(section.kind, Discography(_)) && !album.year.is_empty() {
                album.year.clone()
            } else {
                album.artist.clone().unwrap_or_default()
            };
            media_card(
                format!("section-card:{}", album.id),
                album.title.clone(),
                subtitle,
                album.artwork_url.as_deref(),
                false,
                app,
                cx,
            )
        })),
        SectionItems::Artists(items) => grid.children(items.iter().map(|artist| {
            media_card(
                format!("section-card:{}", artist.id),
                artist.name.clone(),
                text("common-artist"),
                artist.artwork_url.as_deref(),
                true,
                app,
                cx,
            )
        })),
        SectionItems::Tracks(items) if section.kind == SearchSongs => {
            let rows: Vec<(usize, Track)> = items.iter().cloned().enumerate().collect();
            songs_list(app, &rows, "section-track", "section", window, cx)
        }
        SectionItems::Tracks(items) => grid.children(items.iter().map(|track| {
            media_card(
                format!("section-card:{}", track.id),
                track.title.clone(),
                track.artist.clone(),
                track.artwork_url.as_deref(),
                false,
                app,
                cx,
            )
        })),
        SectionItems::Mixes(items) => grid.children(items.iter().map(|mix| {
            let (name, subtitle) = match &mix.kind {
                MixKind::Artist(seed) => {
                    (format!("Mix · {}", seed.artist), mix.artists(3).join(", "))
                }
                MixKind::Repeat => (
                    text("desktop-mix-repeat").into(),
                    text("desktop-mix-repeat-detail").into(),
                ),
                MixKind::Moment => (text("desktop-your-mixes").into(), mix.artists(3).join(", ")),
            };
            let artwork = mix
                .tracks
                .first()
                .and_then(|track| track.artwork_url.as_deref());
            media_card(
                format!("section-card:{}", mix.key()),
                name,
                subtitle,
                artwork,
                false,
                app,
                cx,
            )
        })),
    };
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .child(title),
        )
        .child(grid)
}
