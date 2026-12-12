//! A playlist's page as Spotify's desktop client lays it out: the cover and its details, the
//! action bar with the search and the order, the "Add" and "Name & details" chips, the track
//! table, and the section that finds songs to add.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use chrono::{Datelike, Utc};
use gpui_kit::{
    base::ElementExt,
    component::{
        button::{Button, ButtonVariants},
        input::Input,
        Placement, Sizable,
    },
    prelude::*,
    *,
};
use surco_core::Track;
use surco_engine::{
    i18n,
    state::{
        HiddenColumns, MiddleColumn, Playlist, ShownWidths, State, TableColumns, TITLE_MIN_WIDTH,
    },
    Point as EnginePoint, TableSort, UiAction,
};

use super::{
    chrome::{detail_wash, list_hero, DetailChrome},
    menu as detail_menu,
};
use crate::{
    host::SurcoApp,
    icons::{glyph, tip_at},
    theme::{encore, ACCENT, CONTROL_RADIUS, TEXT_PRIMARY, TEXT_SECONDARY},
    ui::{
        button, cover, menu,
        mobile::{detail_art_size, TOUCH_TARGET},
        mobile_layout,
        modals::{localization_args, localized},
        pages::{
            hero_play_button, is_current_track, playing_bars, section_heading, track_duration,
        },
        sidebar::{self, SearchBar},
        text,
    },
};

/// Below this width the table drops its album and date columns, as Spotify does.
const NARROW_TABLE: f32 = 768.;
/// The table's row inset and the gap between its columns.
const CELL_GAP: f32 = 16.;
const SECONDS_PER_DAY: u64 = 86_400;
const FIND_LIMIT: usize = 10;
const PHONE_ROW: f32 = 60.;
const OVERSCAN: usize = 3;
const COVER_PREFETCH: usize = 12;

#[derive(PartialEq)]
struct PlaylistViewKey {
    id: u64,
    revision: u64,
    query: String,
    sort: Option<TableSort>,
}

struct PlaylistView {
    key: PlaylistViewKey,
    summary: Rc<PlaylistSummary>,
    count: usize,
    order: Option<Vec<usize>>,
    matching: Option<HashSet<String>>,
}

struct PlaylistSummary {
    ids: HashSet<String>,
    seconds: u64,
    downloaded: Cell<Option<(u64, bool)>>,
}

impl PlaylistSummary {
    fn downloaded(&self, state: &State) -> bool {
        let revision = state.downloads_revision();
        if let Some((_, downloaded)) = self.downloaded.get().filter(|(at, _)| *at == revision) {
            return downloaded;
        }
        let downloaded = state.page_downloaded().unwrap_or(false);
        self.downloaded.set(Some((revision, downloaded)));
        downloaded
    }
}

impl PlaylistView {
    fn for_page(
        list: &Playlist,
        state: &State,
        window: &mut Window,
        cx: &mut Context<SurcoApp>,
    ) -> Rc<Self> {
        // Cache one projection. Player ticks and scrolling do not change the filtered order.
        window
            .use_keyed_state("playlist-view", cx, |_, _| None::<Rc<Self>>)
            .update(cx, |cache, _| {
                let query = state.page_search.trim();
                let revision = state.playlist_revision();
                let previous = cache
                    .as_ref()
                    .filter(|view| view.key.id == list.id && view.key.revision == revision);
                if let Some(view) = previous
                    .filter(|view| view.key.query == query && view.key.sort == state.page_sort)
                {
                    return Rc::clone(view);
                }
                let summary = previous.map_or_else(
                    || {
                        Rc::new(PlaylistSummary {
                            ids: list.tracks.iter().map(|track| track.id.clone()).collect(),
                            seconds: list
                                .tracks
                                .iter()
                                .map(|track| track.duration_ms / 1000)
                                .sum(),
                            downloaded: Cell::default(),
                        })
                    },
                    |view| Rc::clone(&view.summary),
                );
                let order = (!query.is_empty() || state.page_sort.is_some()).then(|| {
                    state
                        .page_rows()
                        .into_iter()
                        .map(|(index, _)| index)
                        .collect::<Vec<_>>()
                });
                let count = order.as_ref().map_or(list.tracks.len(), Vec::len);
                let matching = order.as_ref().filter(|_| !query.is_empty()).map(|indices| {
                    indices
                        .iter()
                        .map(|&index| list.tracks[index].id.clone())
                        .collect()
                });
                let view = Rc::new(Self {
                    key: PlaylistViewKey {
                        id: list.id,
                        revision,
                        query: query.to_owned(),
                        sort: state.page_sort.clone(),
                    },
                    summary,
                    count,
                    order,
                    matching,
                });
                *cache = Some(Rc::clone(&view));
                view
            })
    }

    fn indices<'a>(
        &'a self,
        positions: impl Iterator<Item = usize> + 'a,
    ) -> impl Iterator<Item = usize> + 'a {
        positions.map(|position| {
            self.order
                .as_ref()
                .map_or(position, |indices| indices[position])
        })
    }

    fn playing(&self, state: &State) -> bool {
        let ids = self.matching.as_ref().unwrap_or(&self.summary.ids);
        let contains = |track: &Track| ids.contains(track.id.as_str());
        state.player.playing
            && state.current().is_some_and(contains)
            && state
                .player
                .upcoming
                .get(state.player.queued)
                .is_some_and(contains)
    }
}

/// The playlist page for `id`, which the page is showing.
pub(super) fn render(
    app: &mut SurcoApp,
    id: u64,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let state = &app.bridge.state;
    let Some(list) = state.collection.playlist(id) else {
        return div();
    };
    let view = PlaylistView::for_page(list, state, window, cx);
    let playing_here = view.playing(state);
    let reduce_motion = state.settings.reduce_motion;
    let art_url = list.cover().map(String::as_str);
    let large = art_url.map(surco_engine::state::large_cover);
    let art = app
        .artwork
        .cover(state, large.as_deref())
        .or_else(|| app.artwork.cover(state, art_url));
    let art_pending = art_url.is_some_and(|url| state.cover_coming(url))
        || large.as_deref().is_some_and(|url| state.cover_coming(url));
    let tint = art_url.and_then(|url| state.tints.get(url)).copied();
    let profile = &state.profile;
    let profile_art = app.artwork.cover(state, profile.picture.as_deref());
    let title = list.name.clone();
    let empty = list.tracks.is_empty();
    let mut chrome = DetailChrome::new(format!("detail:playlist:{id}"), app, window, cx);
    let compact = width < 560.;
    let inset = if compact { 16. } else { 24. };
    let phone = mobile_layout();
    let cover_size = if phone {
        detail_art_size(width)
    } else if compact {
        128.
    } else if width < 800. {
        192.
    } else {
        232.
    };
    let cover_tile = cover_tile(art, art_pending, cover_size, id, state.motion, cx);

    let editing = phone && state.editing_playlist;
    let hero = div()
        .w_full()
        .px(px(inset))
        .pt(px(if compact { 24. } else { 32. }))
        .pb(px(inset))
        .flex()
        .items_end()
        .gap(px(inset))
        .when(phone, |d| {
            d.flex_col()
                .items_stretch()
                .pt(px(TOUCH_TARGET + crate::safe_area().0))
        })
        .child(if phone {
            div()
                .flex()
                .justify_center()
                .child(cover_tile)
                .into_any_element()
        } else {
            cover_tile.into_any_element()
        })
        .child(hero_info(
            list,
            view.summary.seconds,
            profile.shown(),
            profile_art,
            compact,
            cx,
        ));

    let actions = BarActions {
        download: format!("pl-download:{id}"),
        downloaded: view.summary.downloaded(&app.bridge.state),
        invite: Some(id),
        dated: true,
    };
    let action_bar = if editing {
        div()
    } else {
        bar(app, &actions, playing_here, width, window, cx)
    };
    let selecting = phone && app.bridge.state.selecting.is_some();
    // The rows clear the action bar that floats over the page while selecting.
    let mut body = div()
        .px(px(inset))
        .pb_6()
        .flex()
        .flex_col()
        .when(selecting, |d| d.pb(px(crate::safe_area().1 + 160.)))
        .child(chips(app, id, cx));
    // A phone's "Add" opens a sheet instead, so the section that finds songs is the desktop's only.
    let find_open = !phone
        && if empty {
            !app.bridge.state.playlist_find_shut
        } else {
            app.bridge.state.playlist_find == Some(id)
        };
    let suggestions: Vec<Track> = if selecting || editing {
        Vec::new()
    } else {
        app.bridge
            .state
            .visible_suggestions(|id| view.summary.ids.contains(id))
            .cloned()
            .collect()
    };
    if !empty {
        let rows = if editing {
            edit_rows(view, window, cx)
        } else if phone {
            div()
                .mb_4()
                .child(playlist_rows(view, RowLayout::Phone, None, cx))
        } else {
            let table = Table {
                row: "page-track",
                cover: true,
                index: true,
                header: true,
                sortable: true,
                albums: true,
                dates: true,
            };
            let (cols, hidden) = table_columns(&mut app.bridge.state, table, width - 2. * inset);
            let scroll = chrome.scroll_handle();
            let rows = playlist_rows(view, RowLayout::Desktop(cols), Some(scroll), cx);
            table_body(
                &app.bridge.state,
                Some(&mut chrome),
                rows,
                table,
                cols,
                hidden,
                inset,
                cx,
            )
        };
        body = body.child(rows);
    }
    if find_open {
        body = body.child(find_section(app, id, compact, window, cx));
    }
    if !suggestions.is_empty() {
        body = body.child(suggested(app, &suggestions, cx));
    }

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

/// The cover, which opens the details to change it. Its overlay carries the same corners.
fn cover_tile(
    art: Option<Arc<Image>>,
    pending: bool,
    size: f32,
    id: u64,
    motion: bool,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let face = if art.is_some() || pending {
        crate::ui::skeleton::artwork(
            "playlist-cover-art",
            art,
            pending,
            size,
            encore::RADIUS_BASE,
            motion,
        )
    } else {
        div()
            .size_full()
            .rounded(px(encore::RADIUS_BASE))
            .bg(rgb(0x282828))
            .flex()
            .items_center()
            .justify_center()
            .child(glyph("music-notes", 64., 0x7F7F7F))
    };
    div()
        .id(SharedString::from(format!("pl-cover:{id}")))
        .group("pl-cover")
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(encore::RADIUS_BASE))
        .shadow(vec![BoxShadow {
            color: rgba(0x00000080).into(),
            offset: point(px(0.), px(4.)),
            blur_radius: px(60.),
            spread_radius: px(0.),
            inset: false,
        }])
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            // A phone opens the cover's sheet; the desktop opens the details to change it.
            let action = if mobile_layout() {
                "pl-cover-menu".to_owned()
            } else {
                format!("pl-edit:{id}")
            };
            app.dispatch(UiAction::Clicked { id: action }, cx);
        }))
        .when(mobile_layout(), |d| {
            d.on_prepaint(|bounds, _, _| crate::ui::modals::remember_origin(bounds))
        })
        .child(face)
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(encore::RADIUS_BASE))
                .bg(rgba(0x000000B3))
                .opacity(0.)
                .group_hover("pl-cover", |s| s.opacity(1.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(glyph("pencil", 48., 0xFFFFFF))
                .child(
                    div()
                        .text_base()
                        .text_color(rgb(0xFFFFFF))
                        .child(text("desktop-choose-photo")),
                ),
        )
}

/// The label, the title, the description, and the owner's line with the count and the length.
fn hero_info(
    list: &Playlist,
    seconds: u64,
    owner: &str,
    owner_art: Option<Arc<Image>>,
    compact: bool,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let phone = mobile_layout();
    let label = if list.private {
        text("desktop-playlist-private")
    } else {
        text("desktop-playlist-public")
    };
    let mut info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_2()
        .when(!phone, |d| {
            d.child(div().text_sm().text_color(rgb(TEXT_PRIMARY)).child(label))
        })
        .child(
            div()
                .text_size(px(if compact { 32. } else { 46. }))
                .line_height(px(if compact { 36. } else { 52. }))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .when(compact, |d| d.line_clamp(2))
                .when(!compact, |d| d.truncate())
                .child(list.name.clone()),
        );
    if !list.description.trim().is_empty() {
        info = info.child(
            div()
                .text_sm()
                .text_color(rgba(0xFFFFFFB3))
                .when(compact, |d| d.line_clamp(2))
                .child(list.description.clone()),
        );
    }
    let avatar = match owner_art {
        Some(image) => img(image)
            .size(px(24.))
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(px(24.))
            .rounded_full()
            .bg(rgb(0x333333))
            .flex()
            .items_center()
            .justify_center()
            .child(glyph("profile", 12., TEXT_SECONDARY))
            .into_any_element(),
    };
    let id = list.id;
    info.child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .text_sm()
            .when(!phone, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("pl-collab-plus:{id}")))
                        .size(px(24.))
                        .rounded_full()
                        .bg(rgba(0xFFFFFF1A))
                        .hover(|s| s.bg(rgba(0xFFFFFF33)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.dispatch(
                                UiAction::Clicked {
                                    id: format!("pl-collab:{id}"),
                                },
                                cx,
                            );
                        }))
                        .child(glyph("plus", 14., TEXT_PRIMARY)),
                )
            })
            .child(avatar)
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(owner.to_owned()),
            )
            .when(!phone && !list.tracks.is_empty(), |d| {
                d.child(
                    div()
                        .text_color(rgba(0xFFFFFFB3))
                        .child(format!("• {}", meta_line(list.tracks.len(), seconds))),
                )
            })
            .when(phone && list.private, |d| {
                d.child(div().text_color(rgba(0xFFFFFFB3)).child(label))
            }),
    )
    .when(phone && !list.tracks.is_empty(), |d| {
        d.child(
            div()
                .text_sm()
                .text_color(rgba(0xFFFFFFB3))
                .child(phone_meta(list.tracks.len(), seconds)),
        )
    })
}

/// "12 songs, 1 hr 5 min"; the length is left out while it is not known, and the hours when none.
fn meta_line(count: usize, total: u64) -> String {
    let songs = localized!("desktop-playlist-songs", count = count);
    if total == 0 {
        return songs;
    }
    let (hours, minutes) = ((total / 3600) as usize, (total % 3600 / 60) as usize);
    let time = if hours > 0 {
        localized!("desktop-playlist-time", hours = hours, minutes = minutes)
    } else {
        localized!("desktop-playlist-minutes", minutes = minutes)
    };
    localized!("desktop-playlist-meta", songs = songs, time = time)
}

/// The phone's line under the owner: "12 songs • 2 h 13 m", or "13 min" under an hour.
fn phone_meta(count: usize, total: u64) -> String {
    let songs = localized!("desktop-playlist-songs", count = count);
    if total == 0 {
        return songs;
    }
    let (hours, minutes) = (total / 3600, total % 3600 / 60);
    let time = if hours > 0 {
        format!("{hours} h {minutes} m")
    } else {
        format!("{minutes} min")
    };
    format!("{songs} • {time}")
}

/// What a track page's action bar offers beyond play and shuffle.
pub(super) struct BarActions {
    /// The action of the download toggle.
    pub(super) download: String,
    pub(super) downloaded: bool,
    /// The playlist whose invite icon shows, which only playlists have.
    pub(super) invite: Option<u64>,
    /// Whether the tracks have the dates they were added, which the order menu offers only then.
    pub(super) dated: bool,
}

/// The play button, the icons, the "…" menu, and the search and order on the right.
pub(super) fn bar(
    app: &mut SurcoApp,
    actions: &BarActions,
    playing_here: bool,
    width: f32,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let compact = width < 560.;
    let phone = mobile_layout();
    let icon_sort = width < 640.;
    let gap = if compact { 8. } else { 16. };
    // An empty playlist shows only its invite and "…" on the left, and its order on the right.
    let empty = actions
        .invite
        .and_then(|id| app.bridge.state.collection.playlist(id))
        .is_some_and(|list| list.tracks.is_empty());
    let shuffle = app.bridge.state.player.shuffle;
    let downloaded = actions.downloaded;
    let page_searching = app.bridge.state.page_searching;
    // Playlists' phone bar drops search and order, which move to chips.
    if phone && actions.invite.is_some() {
        return phone_bar(app, actions, playing_here, empty, shuffle, downloaded, cx);
    }
    let search = sidebar::search_bar(
        app,
        SearchBar {
            click: "page-search",
            input: "page-query",
            tween: "page-search-tween",
            placeholder: text("desktop-search-page"),
            searching: page_searching,
            query: app.bridge.state.page_search.clone(),
            wide: false,
            travel: if compact { 124. } else { 168. },
            fill: false,
            open_now: |state| state.page_searching,
        },
        window,
        cx,
    );
    let order = app
        .bridge
        .state
        .page_sort
        .as_ref()
        .map_or("own", |sort| sort.key.as_str())
        .to_owned();
    let current = orders()
        .iter()
        .find(|(key, _)| *key == order)
        .map_or("", |(_, label)| *label);
    let items = order_items(&order, actions.dated);
    let sort_label = text("desktop-sort-button");
    // Text style: the ghost style paints a pill behind the trigger, which Spotify's does not.
    let trigger = Button::new("page-sort-trigger")
        .text()
        .small()
        .p_0()
        .rounded_full()
        .when(icon_sort, |button| button.size(px(32.)))
        .when(phone, |button| button.size(px(TOUCH_TARGET)))
        .accessibility_label(sort_label)
        .child(
            div()
                .group("page-sort")
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .group_hover("page-sort", |s| s.text_color(rgb(TEXT_PRIMARY)))
                .when(!icon_sort, |d| d.child(current))
                .child(
                    glyph("sort", 16., TEXT_SECONDARY)
                        .group_hover("page-sort", |s| s.text_color(rgb(TEXT_PRIMARY))),
                ),
        );
    let sort = menu::dropdown("page-sort-menu", trigger, 224., items, None, cx);
    if phone {
        // Pages without chips keep search and order on a row under the actions.
        return div()
            .flex()
            .flex_col()
            .child(phone_bar(
                app,
                actions,
                playing_here,
                empty,
                shuffle,
                downloaded,
                cx,
            ))
            .child(
                div()
                    .px_4()
                    .pb_2()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .when(!empty, |d| d.child(search))
                    .child(sort),
            );
    }

    let mut actions = div()
        .flex()
        .items_center()
        .when(phone, |d| d.flex_wrap())
        .gap(px(if compact { gap } else { 24. }))
        .when(!empty, |d| {
            d.child(hero_play_button("page-play", playing_here, cx))
                .child(bar_icon(
                    "page-shuffle".to_owned(),
                    "surco/shuffle.svg",
                    text("desktop-shuffle-on"),
                    shuffle,
                    cx,
                ))
                .child(bar_icon(
                    actions.download.clone(),
                    if downloaded {
                        "surco/downloaded.svg"
                    } else {
                        "surco/download-circle.svg"
                    },
                    if downloaded {
                        text("desktop-remove-download")
                    } else {
                        text("desktop-download-offline")
                    },
                    downloaded,
                    cx,
                ))
        })
        .children(actions.invite.map(|id| {
            bar_icon(
                format!("pl-collab:{id}"),
                "icons/user-plus.svg",
                text("desktop-lib-invite"),
                false,
                cx,
            )
        }));
    if let Some(more) = detail_menu::trigger(&app.bridge.state, cx) {
        actions = actions.child(more);
    }
    div()
        .p(px(if compact { 16. } else { 24. }))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(gap))
        .child(actions)
        .child(
            div()
                .ml_auto()
                .flex()
                .items_center()
                .gap(px(gap))
                .when(!empty, |d| d.child(search))
                .child(sort),
        )
}

/// The phone's action row in Spotify's arrangement: `left` holds the secondary actions, `right` the
/// shuffle and the 56px play. Every phone detail page builds its row with this.
pub(super) fn phone_row(left: Div, right: Div) -> Div {
    div()
        .px_4()
        .py_2()
        .flex()
        .items_center()
        .justify_between()
        .child(left)
        .child(right)
}

/// The phone's bar: download and "…" on the left; shuffle and the 56px play on the right.
fn phone_bar(
    app: &mut SurcoApp,
    actions: &BarActions,
    playing_here: bool,
    empty: bool,
    shuffle: bool,
    downloaded: bool,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let mut left = div().flex().items_center().gap_1();
    if !empty {
        left = left.child(bar_icon(
            actions.download.clone(),
            if downloaded {
                "surco/downloaded.svg"
            } else {
                "surco/download-circle.svg"
            },
            if downloaded {
                text("desktop-remove-download")
            } else {
                text("desktop-download-offline")
            },
            downloaded,
            cx,
        ));
    }
    if let Some(more) = detail_menu::trigger(&app.bridge.state, cx) {
        left = left.child(more);
    }
    let mut right = div().flex().items_center().gap_2();
    if !empty {
        right = right
            .child(bar_icon(
                "page-shuffle".to_owned(),
                "surco/shuffle.svg",
                text("desktop-shuffle-on"),
                shuffle,
                cx,
            ))
            .child(hero_play_button("page-play", playing_here, cx));
    }
    phone_row(left, right)
}

/// The order keys with their labels, in the order menu's order.
fn orders() -> [(&'static str, &'static str); 6] {
    [
        ("own", text("desktop-sort-custom")),
        ("title", text("common-title")),
        ("artist", text("common-artist")),
        ("album", text("common-album")),
        ("added", text("desktop-date-added")),
        ("duration", text("desktop-duration")),
    ]
}

/// The order menu's items, the `order` one checked; "added" is offered only when `dated`.
fn order_items(order: &str, dated: bool) -> Vec<menu::Item> {
    let mut items = vec![menu::Item::new(text("desktop-sort-by"), |_, _| {}).disabled()];
    for (index, (key, label)) in orders()
        .into_iter()
        .filter(|(key, _)| dated || *key != "added")
        .enumerate()
    {
        let action = format!("page-sort:{key}");
        let mut item = menu::Item::new(
            label,
            move |app: &mut SurcoApp, cx: &mut Context<SurcoApp>| {
                app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
            },
        )
        .checked(order == key)
        .active(order == key);
        if index == 0 {
            item = item.separator_before();
        }
        items.push(item);
    }
    items
}

/// A 32px action icon: grey, white under the pointer, lit in accent while `active`.
fn bar_icon(
    id: String,
    path: &'static str,
    tip: &'static str,
    active: bool,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let group = SharedString::from(format!("bar-icon:{id}"));
    let action = id.clone();
    let icon = svg()
        .path(path)
        .size(px(32.))
        .flex_shrink_0()
        .text_color(rgb(if active {
            encore::BRIGHT_ACCENT_BASE
        } else {
            TEXT_SECONDARY
        }))
        .when(!active, |s| {
            s.group_hover(group.clone(), |s| s.text_color(rgb(TEXT_PRIMARY)))
        });
    let button = div()
        .id(SharedString::from(id.clone()))
        .group(group)
        .size(px(if mobile_layout() { TOUCH_TARGET } else { 32. }))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(icon);
    tip_at(button, format!("tip:{id}"), tip, Placement::Top)
}

/// The chips under the action bar: adding a song, the name and details, and on a phone, in one
/// row that scrolls sideways, the order and the selection.
fn chips(app: &SurcoApp, id: u64, cx: &mut Context<SurcoApp>) -> Div {
    if mobile_layout() && app.bridge.state.selecting.is_some() {
        let state = &app.bridge.state;
        let count = state.selection_count();
        let all = count > 0 && count == state.page_rows().len();
        let label = if all {
            text("mobile-select-none")
        } else {
            text("mobile-select-all")
        };
        return div()
            .pb_4()
            .flex()
            .items_center()
            .gap_2()
            .child(chip(
                "select-cancel".to_owned(),
                "close",
                text("mobile-select-cancel"),
                cx,
            ))
            .child(chip("select-all".to_owned(), "check", label, cx))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(localized!("mobile-select-count", count = count)),
            );
    }
    if mobile_layout() && app.bridge.state.editing_playlist {
        return div().pb_4().flex().child(chip(
            "edit-done".to_owned(),
            "check",
            text("mobile-edit-done"),
            cx,
        ));
    }
    let find = chip(
        format!("pl-find:{id}"),
        "plus",
        text("common-recommended-add"),
        cx,
    );
    let edit_mode = chip("edit-mode".to_owned(), "pencil", text("mobile-edit"), cx);
    let edit = chip(
        format!("pl-edit:{id}"),
        "pencil",
        text("desktop-playlist-details"),
        cx,
    );
    if mobile_layout() {
        let row = div()
            .id("pl-chips")
            .w_full()
            .flex()
            .gap_2()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .child(find)
            .child(edit_mode)
            .child(edit)
            .child(sort_chip(app, cx))
            .child(chip(
                "select-mode".to_owned(),
                "check",
                text("mobile-select"),
                cx,
            ));
        return div().pb_4().child(row);
    }
    div()
        .pb_4()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(find)
        .child(edit)
}

/// The phone's action bar over the page while selecting: what the picked rows can do, dimmed and
/// inert until a row is picked. "Add to playlist" opens the lists under it.
/// Select mode's actions, floating `bottom` px above the window's foot (over the mini player).
pub(crate) fn select_bar(app: &SurcoApp, bottom: f32, cx: &mut Context<SurcoApp>) -> Div {
    let state = &app.bridge.state;
    let enabled = state
        .selecting
        .as_ref()
        .is_some_and(|rows| !rows.is_empty());
    let cancel = Button::new("select-cancel")
        .text()
        .size(px(TOUCH_TARGET))
        .p_0()
        .flex_shrink_0()
        .accessibility_label(text("mobile-select-cancel"))
        .child(glyph("close", 20., TEXT_PRIMARY));
    let mut actions = div()
        .id("select-actions")
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .child(select_action(
            "select-add",
            select_button("select-add", "menu-plus", text("mobile-select-add")),
            enabled,
            cx,
        ))
        .child(select_action(
            "select-queue",
            select_button(
                "select-queue",
                "menu-add-queue",
                text("mobile-select-queue"),
            ),
            enabled,
            cx,
        ))
        .child(select_action(
            "select-like",
            select_button("select-like", "heart", text("mobile-select-like")),
            enabled,
            cx,
        ))
        .child(select_action(
            "select-download",
            select_button("select-download", "download", text("mobile-select-download")),
            enabled,
            cx,
        ));
    // Moving and removing only make sense in the own list, in its order.
    if state.can_reorder_selection() {
        actions = actions
            .child(select_action(
                "select-top",
                select_button("select-top", "arrow-up", text("mobile-select-top")),
                enabled,
                cx,
            ))
            .child(select_action(
                "select-bottom",
                select_button("select-bottom", "arrow-down", text("mobile-select-bottom")),
                enabled,
                cx,
            ))
            .child(select_action(
                "select-remove",
                select_button("select-remove", "menu-delete", text("mobile-select-remove")),
                enabled,
                cx,
            ));
    }
    div()
        .absolute()
        .bottom(px(bottom))
        .left(px(16.))
        .right(px(16.))
        .h(px(56.))
        .px_1()
        .rounded(px(12.))
        .bg(rgb(0x2A2A2A))
        .flex()
        .items_center()
        .child(select_action("select-cancel", cancel, true, cx))
        .child(actions)
}

fn select_button(id: &'static str, icon: &'static str, label: &'static str) -> Button {
    let face = div()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .text_xs()
        .text_color(rgb(TEXT_PRIMARY))
        .child(glyph(icon, 20., TEXT_PRIMARY))
        .child(label);
    Button::new(id)
        .text()
        .h(px(TOUCH_TARGET))
        .flex_1()
        // The bar scrolls sideways, so a button keeps its width rather than shrinking to fit.
        .min_w(px(72.))
        .p_0()
        .child(face)
}

/// A bar's action: it dispatches `action` on a click, and takes none while `enabled` is false.
fn select_action(
    action: &'static str,
    button: Button,
    enabled: bool,
    cx: &mut Context<SurcoApp>,
) -> AnyElement {
    if !enabled {
        return button.opacity(0.4).into_any_element();
    }
    button
        .on_click(cx.listener(move |app, _, window, cx| {
            app.root_focus.focus(window, cx);
            app.dispatch(
                UiAction::Clicked {
                    id: action.to_owned(),
                },
                cx,
            );
        }))
        .into_any_element()
}

/// The phone's "Sort" chip, which opens the order menu under it as the desktop's trigger does.
fn sort_chip(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> impl IntoElement {
    let order = app
        .bridge
        .state
        .page_sort
        .as_ref()
        .map_or("own", |sort| sort.key.as_str());
    let items = order_items(order, true);
    let button = Button::new("pl-sort-chip")
        .text()
        .small()
        .p_0()
        .h(px(32.))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .child(glyph("sort", 16., TEXT_PRIMARY))
                .child(text("desktop-sort")),
        );
    chip_shell().child(menu::dropdown(
        "page-sort-menu",
        button,
        224.,
        items,
        None,
        cx,
    ))
}

/// A chip's pill: 32px with 12px sides on a phone, 40px with 16px sides on the desktop.
fn chip_shell() -> Div {
    let phone = mobile_layout();
    div()
        .h(px(if phone { 32. } else { 40. }))
        .px(px(if phone { 12. } else { 16. }))
        .rounded_full()
        .bg(rgba(0xFFFFFF1A))
        .flex()
        .flex_shrink_0()
        .items_center()
}

fn chip(
    id: String,
    icon: &'static str,
    label: &'static str,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let action = id.clone();
    let phone = mobile_layout();
    let text_label = div()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(TEXT_PRIMARY))
        .child(label);
    chip_shell()
        .id(SharedString::from(id))
        .gap_2()
        .hover(|s| s.bg(rgba(0xFFFFFF24)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(glyph(icon, if phone { 16. } else { 20. }, TEXT_PRIMARY))
        .child(if phone {
            text_label.text_sm()
        } else {
            text_label.text_base()
        })
}

/// The columns a table shows beyond its title: each middle column when it is wide enough, and
/// the length when it is not put away.
#[derive(Clone, Copy)]
struct Shown {
    album: bool,
    date: bool,
    duration: bool,
}

/// Columns of a table: the index, the title (with its cover, if any), the middle columns that
/// are shown, and the end slot with the length and the buttons.
#[derive(Clone, Copy)]
struct Columns {
    /// Whether the table numbers its rows, with the index column.
    numbered: bool,
    index: f32,
    title: f32,
    album: Option<f32>,
    date: Option<f32>,
    /// The middle columns in the order they show.
    order: [MiddleColumn; 2],
    end: f32,
    gap: f32,
}

impl Columns {
    fn middle(&self, column: MiddleColumn) -> Option<f32> {
        match column {
            MiddleColumn::Album => self.album,
            MiddleColumn::Date => self.date,
        }
    }
}

/// The width of the end slot: the length, between the like and the menu buttons.
const END_WIDTH: f32 = 120.;
/// The end slot without its length: the like and the menu, with the gap between them.
const END_BUTTONS: f32 = 68.;
/// Five characters of length, right-aligned.
const LENGTH_WIDTH: f32 = 40.;
const COVER_SIZE: f32 = 40.;
const ROW_PAD: f32 = 16.;

/// The columns of a table of `width`. The middle columns keep the widths the user dragged them
/// to, and the title takes the rest, shrinking them only when it would drop under its minimum.
fn columns(width: f32, numbered: bool, shown: Shown, widths: TableColumns) -> Columns {
    let index = match (numbered, width < 560.) {
        (false, _) => 0.,
        (true, true) => 36.,
        (true, false) => 16.,
    };
    let end = if shown.duration {
        END_WIDTH
    } else {
        END_BUTTONS
    };
    let middle = usize::from(shown.album) + usize::from(shown.date);
    // The index when shown, the title, end, and the middle columns, with a gap between each pair.
    let gaps = CELL_GAP * (1 + usize::from(numbered) + middle) as f32;
    let flexible = (width - 2. * ROW_PAD - index - end - gaps).max(0.);
    let wanted = [
        shown.album.then_some(widths.album_width),
        shown.date.then_some(widths.date_width),
    ]
    .into_iter()
    .flatten()
    .sum::<f32>();
    let room = (flexible - TITLE_MIN_WIDTH).max(0.);
    let fit = if wanted > room { room / wanted } else { 1. };
    let album = shown.album.then_some(widths.album_width * fit);
    let date = shown.date.then_some(widths.date_width * fit);
    Columns {
        numbered,
        index,
        title: flexible - album.unwrap_or_default() - date.unwrap_or_default(),
        album,
        date,
        order: widths.order,
        end,
        gap: CELL_GAP,
    }
}

/// The 8px strip over a boundary of two columns: dragged to resize them, and a double click
/// gives them their default widths again. Its line shows while the head is hovered.
fn resize_boundary(
    id: String,
    x: f32,
    group: SharedString,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let drag_id = id.clone();
    div()
        .id(SharedString::from(id))
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(x - 4.))
        .w(px(8.))
        .cursor_col_resize()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let position =
                    EnginePoint::new(f32::from(event.position.x), f32::from(event.position.y));
                app.dispatch(
                    UiAction::DragStarted {
                        id: drag_id.clone(),
                        position,
                    },
                    cx,
                );
            }),
        )
        .on_click(cx.listener(|app, event: &ClickEvent, _, cx| {
            if event.click_count() >= 2 {
                app.dispatch(
                    UiAction::Clicked {
                        id: "tracks:resize:reset".into(),
                    },
                    cx,
                );
            }
        }))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(3.5))
                .w(px(1.))
                .bg(rgba(0xFFFFFF4D))
                .opacity(0.)
                .group_hover(group, |s| s.opacity(1.)),
        )
}

/// The accent line where a dragged middle column will land.
fn drop_line(x: f32) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(x - 0.5))
        .w(px(1.))
        .bg(rgb(0x1ED760))
}

/// The "E" that marks an explicit track: a 16px square beside the artists.
fn explicit_badge() -> impl IntoElement {
    div()
        .size(px(16.))
        .flex_shrink_0()
        .rounded(px(2.))
        .bg(rgb(0xB3B3B3))
        .text_color(rgb(0x121212))
        .text_size(px(10.))
        .font_weight(FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .child("E")
}

/// What a track table lists: each row's id prefix, whether a cover leads the title, whether the
/// rows are numbered, and the head over the rows. A sortable head sorts the rows and opens the
/// Columns menu on a click.
#[derive(Clone, Copy)]
pub(in crate::ui::pages) struct Table {
    pub row: &'static str,
    pub cover: bool,
    /// Whether the rows show their place, which the search's song lists do not.
    pub index: bool,
    pub header: bool,
    pub sortable: bool,
    /// The album column, for tracks that come from more than one album.
    pub albums: bool,
    pub dates: bool,
}

/// The track table of a page, whose head sticks under the page header as it scrolls past (when
/// `chrome` is given). Rows are numbered by their place in the page's own order.
pub(in crate::ui::pages) fn track_table(
    app: &mut SurcoApp,
    chrome: Option<&mut DetailChrome>,
    rows_data: &[(usize, Track)],
    table: Table,
    inset: f32,
    width: f32,
    cx: &mut Context<SurcoApp>,
) -> Div {
    if mobile_layout() {
        return div()
            .w_full()
            .mb_4()
            .flex()
            .flex_col()
            .children(rows_data.iter().map(|(index, track)| {
                let row = format!("{}:{index}", table.row);
                let art = table.cover.then(|| {
                    let url = track.artwork_url.as_deref();
                    row_art(&row, url, app.cover(url), 44., &app.bridge.state)
                });
                mobile_track_row(row, track, art, &app.bridge.state, cx)
            }));
    }
    let (cols, hidden) = table_columns(&mut app.bridge.state, table, width - 2. * inset);
    let mut rows = div().flex().flex_col();
    // Picked rows that touch share one block: only its outer corners are rounded.
    let picked = |at: Option<&(usize, Track)>| {
        at.zip(app.bridge.state.selecting.as_ref())
            .is_some_and(|((index, _), rows)| rows.contains(&format!("{}:{index}", table.row)))
    };
    let joins: Vec<(bool, bool)> = (0..rows_data.len())
        .map(|at| {
            (
                at > 0 && picked(rows_data.get(at - 1)),
                picked(rows_data.get(at + 1)),
            )
        })
        .collect();
    for ((orig_index, track), joined) in rows_data.iter().zip(joins) {
        let row_id = format!("{}:{orig_index}", table.row);
        let art = table.cover.then(|| {
            let url = track.artwork_url.as_deref();
            row_art(&row_id, url, app.cover(url), COVER_SIZE, &app.bridge.state)
        });
        rows = rows.child(track_row(
            row_id,
            *orig_index,
            track,
            art,
            None,
            cols,
            joined,
            &app.bridge.state,
            cx,
        ));
    }
    if table.row == "page-track" {
        let indices: Vec<usize> = rows_data.iter().map(|(index, _)| *index).collect();
        let row_at_position =
            Rc::new(move |at: usize| indices.get(at).map(|index| format!("page-track:{index}")));
        let scroll = chrome.as_ref().map(|chrome| chrome.scroll_handle());
        rows = rows
            .relative()
            .child(marquee_layer(row_at_position, rows_data.len(), scroll, cx));
    }
    table_body(
        &app.bridge.state,
        chrome,
        rows.into_any_element(),
        table,
        cols,
        hidden,
        inset,
        cx,
    )
}

fn table_columns(state: &mut State, table: Table, width: f32) -> (Columns, HiddenColumns) {
    let wide = width >= NARROW_TABLE;
    let hidden = if table.sortable {
        state.settings.hidden_columns
    } else {
        HiddenColumns::default()
    };
    let shown = Shown {
        album: table.albums && wide && !hidden.album,
        date: table.dates && wide && !hidden.date,
        duration: !hidden.duration,
    };
    let cols = columns(width, table.index, shown, state.settings.table_columns);
    // The drag of a boundary starts from the widths the columns were drawn at.
    state.shown_widths = ShownWidths {
        title: cols.title,
        album: cols.album.unwrap_or_default(),
        date: cols.date.unwrap_or_default(),
    };
    (cols, hidden)
}

#[allow(clippy::too_many_arguments)]
fn table_body(
    state: &State,
    chrome: Option<&mut DetailChrome>,
    rows: AnyElement,
    table: Table,
    cols: Columns,
    hidden: HiddenColumns,
    inset: f32,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let sort = state.page_sort.as_ref();
    let drag = state.column_move();
    let body = div()
        .w_full()
        .mb_4()
        .flex()
        .flex_col()
        .when(table.header, |d| {
            d.child(head(cols, sort, &table, hidden, drag, "head", cx).mb_4())
        })
        .child(rows);
    match chrome {
        Some(chrome) if table.header => {
            chrome.sticky_row(head(cols, sort, &table, hidden, drag, "sticky", cx), inset);
            chrome.track_table(body)
        }
        _ => body,
    }
}

enum RowLayout {
    Desktop(Columns),
    Phone,
    Edit(Rc<RefCell<EditDrag>>),
}

fn row_window(
    bounds: Bounds<Pixels>,
    viewport: Bounds<Pixels>,
    height: f32,
    count: usize,
    overscan: usize,
) -> Range<usize> {
    let top = f64::from(f32::from(bounds.top()));
    let height = f64::from(height);
    let first = ((f64::from(f32::from(viewport.top())) - top) / height).floor() as usize;
    let end = ((f64::from(f32::from(viewport.bottom())) - top) / height).ceil();
    let end = (end + overscan as f64) as usize;
    first.saturating_sub(overscan).min(count)..end.min(count)
}

fn playlist_rows(
    view: Rc<PlaylistView>,
    layout: RowLayout,
    scroll: Option<ScrollHandle>,
    cx: &Context<SurcoApp>,
) -> AnyElement {
    let height = match &layout {
        RowLayout::Desktop(_) => encore::ROW_HEIGHT,
        RowLayout::Phone | RowLayout::Edit(_) => PHONE_ROW,
    };
    let total = px(height) * view.count;
    let app = cx.weak_entity();
    let desktop = matches!(layout, RowLayout::Desktop(_));
    let at = view.clone();
    let row_at_position: Rc<dyn Fn(usize) -> Option<String>> = Rc::new(move |position| {
        at.indices(position..position + 1)
            .next()
            .map(|index| format!("page-track:{index}"))
    });
    let marquee = desktop.then(|| marquee_layer(row_at_position.clone(), view.count, scroll, cx));
    // Reserve the full scroll extent. Prepaint sees the actual clipped viewport after scroll,
    // including touch momentum, without adding a second scroll container or a one-frame delay.
    let rows = canvas(
        move |bounds, window, cx| {
            let drag = match &layout {
                RowLayout::Edit(drag) => {
                    let mut drag = drag.borrow_mut();
                    drag.handles.clear();
                    drag.from.map(|index| (index, drag.offset))
                }
                _ => None,
            };
            let viewport = window.content_mask().bounds;
            let positions = row_window(bounds, viewport, height, view.count, OVERSCAN);
            let prefetch = row_window(bounds, viewport, height, view.count, COVER_PREFETCH);
            if prefetch.is_empty() {
                return Vec::new();
            }
            let now = Utc::now().timestamp() as u64;
            let id = view.key.id;
            let mut rows = app
                .update(cx, |app, cx| {
                    // Fetch visible rows first, then warm thumbnails on either side of the viewport.
                    let covers = positions
                        .clone()
                        .chain(positions.end..prefetch.end)
                        .chain((prefetch.start..positions.start).rev());
                    let commands = app
                        .bridge
                        .state
                        .playlist_row_covers(id, view.indices(covers));
                    app.send(commands);
                    let state = &app.bridge.state;
                    let Some(list) = state.collection.playlist(id) else {
                        return Vec::new();
                    };
                    // Picked rows that touch share one block, so each row needs its neighbours' picks.
                    let picked = |position: usize| {
                        position < view.count
                            && view.indices(position..position + 1).next().is_some_and(|index| {
                                state.selecting.as_ref().is_some_and(|rows| {
                                    rows.contains(&format!("page-track:{index}"))
                                })
                            })
                    };
                    positions
                        .clone()
                        .zip(view.indices(positions.clone()))
                        .map(|(position, index)| {
                            let joined = (
                                position > 0 && picked(position - 1),
                                picked(position + 1),
                            );
                            let track = &list.tracks[index];
                            let url = track.artwork_url.as_deref();
                            let image = app.artwork.cover(state, url);
                            let row = format!("page-track:{index}");
                            match &layout {
                                RowLayout::Desktop(cols) => {
                                    let date = cols
                                        .date
                                        .and_then(|_| list.added_at(index))
                                        .and_then(|at| added_label(at, now));
                                    let art = row_art(&row, url, image, COVER_SIZE, state);
                                    track_row(row, index, track, Some(art), date, *cols, joined, state, cx)
                                        .into_any_element()
                                }
                                RowLayout::Phone => {
                                    let art = row_art(&row, url, image, 44., state);
                                    mobile_track_row(row, track, Some(art), state, cx)
                                        .into_any_element()
                                }
                                RowLayout::Edit(drag) => {
                                    let art = row_art(&row, url, image, 44., state);
                                    edit_row(index, track, art, drag, cx).into_any_element()
                                }
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let space = size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::Definite(px(height)),
            );
            for ((row, index), position) in rows
                .iter_mut()
                .zip(view.indices(positions.clone()))
                .zip(positions)
            {
                let offset = drag
                    .filter(|(lifted, _)| *lifted == index)
                    .map_or(0., |(_, offset)| offset);
                let origin = bounds.origin + point(px(0.), px(height) * position + px(offset));
                row.prepaint_as_root(origin, space, window, cx);
            }
            rows
        },
        |_, rows, window, cx| {
            for mut row in rows {
                row.paint(window, cx);
            }
        },
    )
    .w_full()
    .h(total)
    .flex_shrink_0();
    match marquee {
        Some(marquee) => div()
            .relative()
            .w_full()
            .h(total)
            .flex_shrink_0()
            .child(rows)
            .child(marquee)
            .into_any_element(),
        None => rows.into_any_element(),
    }
}

/// Edge of the page, in pixels, where a drag starts to scroll it.
const MARQUEE_EDGE: f32 = 56.;

/// The row under a pointer at `pointer_y`, rows of `height` from `top`, clamped to the table.
fn row_at(pointer_y: f32, top: f32, height: f32, count: usize) -> Option<usize> {
    (count > 0).then(|| {
        ((pointer_y - top) / height)
            .floor()
            .clamp(0., (count - 1) as f32) as usize
    })
}

/// Pixels the page scrolls this frame during a drag, negative up: zero away from its top and
/// bottom edges, and faster the further past an edge the pointer is.
fn edge_speed(pointer_y: f32, top: f32, bottom: f32) -> f32 {
    let past = if pointer_y < top + MARQUEE_EDGE {
        pointer_y - (top + MARQUEE_EDGE)
    } else if pointer_y > bottom - MARQUEE_EDGE {
        pointer_y - (bottom - MARQUEE_EDGE)
    } else {
        0.
    };
    past.clamp(-120., 120.) * 0.35
}

/// Drag-to-select over a page's rows: a press on a row starts a drag (see `track_row`), and while
/// the button is held the rows the pointer passes are picked as a range. Near the page's top or
/// bottom edge the page scrolls on. Painted without a hitbox, so it never takes a click from a row.
fn marquee_layer(
    rows: Rc<dyn Fn(usize) -> Option<String>>,
    count: usize,
    scroll: Option<ScrollHandle>,
    cx: &Context<SurcoApp>,
) -> impl IntoElement {
    let app = cx.weak_entity();
    // Mouse listeners can only be registered while painting.
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            if !app
                .read_with(cx, |app, _| app.marquee.is_some())
                .unwrap_or(false)
            {
                return;
            }
            let height = encore::ROW_HEIGHT;
            let pointer = window.mouse_position();
            let mut top = f32::from(bounds.top());
            if let Some(scroll) = &scroll {
                let viewport = window.content_mask().bounds;
                let speed = edge_speed(
                    f32::from(pointer.y),
                    f32::from(viewport.top()),
                    f32::from(viewport.bottom()),
                );
                let mut offset = scroll.offset();
                let max = f32::from(scroll.max_offset().y);
                let y = (f32::from(offset.y) - speed).clamp(-max, 0.);
                let moved = y - f32::from(offset.y);
                if moved != 0. {
                    offset.y = px(y);
                    scroll.set_offset(offset);
                    top += moved;
                    window.request_animation_frame();
                }
            }
            let up = app.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    up.update(cx, |app, cx| {
                        app.marquee = None;
                        cx.notify();
                    })
                    .ok();
                }
            });
            let moving = app.clone();
            let on_move = rows.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                moving
                    .update(cx, |app, cx| {
                        if event.pressed_button != Some(MouseButton::Left) {
                            app.marquee = None;
                            cx.notify();
                        } else if let Some(row) =
                            row_at(f32::from(event.position.y), top, height, count)
                                .and_then(|at| on_move(at))
                        {
                            extend_marquee(app, row, cx);
                        }
                    })
                    .ok();
            });
            // The row under the pointer, once the page has moved under it.
            if let Some(row) =
                row_at(f32::from(pointer.y), top, height, count).and_then(|at| rows(at))
            {
                app.update(cx, |app, cx| extend_marquee(app, row, cx)).ok();
            }
        },
    )
    .absolute()
    .inset_0()
}

/// Picks the rows from the drag's anchor to `row`, when the pointer has reached a new row.
fn extend_marquee(app: &mut SurcoApp, row: String, cx: &mut Context<SurcoApp>) {
    if app.marquee.as_ref() != Some(&row) {
        app.marquee = Some(row.clone());
        app.dispatch(
            UiAction::Clicked {
                id: format!("select-range:{row}"),
            },
            cx,
        );
    }
}

fn row_art(
    row: &str,
    url: Option<&str>,
    image: Option<Arc<Image>>,
    side: f32,
    state: &State,
) -> Div {
    crate::ui::skeleton::artwork(
        format!("track-art:{row}"),
        image,
        url.is_some_and(|url| state.cover_coming(url)),
        side,
        CONTROL_RADIUS,
        state.motion,
    )
}

fn mobile_track_row(
    row: String,
    track: &Track,
    art: Option<Div>,
    state: &State,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let current = is_current_track(state, &track.id);
    let playing = current && state.player.playing;
    let more = format!("more:{row}");
    let press = more.clone();
    // While selecting, a row's tap picks it instead of playing it, and its options are not offered.
    let selecting = state.selecting.is_some();
    let picked = state
        .selecting
        .as_ref()
        .is_some_and(|rows| rows.contains(&row));
    let tap = if selecting {
        format!("select-toggle:{row}")
    } else {
        row.clone()
    };
    let mark = selecting.then(|| {
        let circle = div()
            .size(px(24.))
            .flex_shrink_0()
            .rounded_full()
            .border_2()
            .border_color(rgba(0xFFFFFF99))
            .flex()
            .items_center()
            .justify_center();
        if picked {
            circle
                .bg(rgb(ACCENT))
                .border_color(rgb(ACCENT))
                .child(glyph("check", 14., 0x000000))
        } else {
            circle
        }
    });
    let title = div()
        .flex()
        .min_w_0()
        .items_center()
        .gap_1()
        .when(playing, |d| d.child(playing_bars(&row, state.motion)))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(rgb(if current {
                    encore::TEXT_BRIGHT_ACCENT
                } else {
                    TEXT_PRIMARY
                }))
                .child(track.title.clone()),
        );
    let artist = div()
        .flex()
        .min_w_0()
        .items_center()
        .gap_1()
        .text_sm()
        .text_color(rgb(TEXT_SECONDARY))
        .when(state.is_saved(&track.id), |d| {
            d.child(glyph("downloaded", 14., encore::TEXT_BRIGHT_ACCENT))
        })
        .when(track.explicit, |d| d.child(explicit_badge()))
        .child(div().min_w_0().truncate().child(track.artist.clone()));
    div()
        .id(SharedString::from(format!("mobile-track:{row}")))
        .w_full()
        .min_h(px(PHONE_ROW))
        .flex()
        .items_center()
        .child(
            div()
                .id(SharedString::from(row.clone()))
                .flex()
                .flex_1()
                .min_w_0()
                .min_h(px(PHONE_ROW))
                .items_center()
                .gap_3()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.root_focus.focus(window, cx);
                    app.dispatch(UiAction::Clicked { id: tap.clone() }, cx);
                }))
                .on_aux_click(cx.listener(move |app, event: &ClickEvent, window, cx| {
                    // A long press opens the row's options menu, as the ⋯ does.
                    if !matches!(event, ClickEvent::Touch(tap) if tap.long_press) {
                        return;
                    }
                    cx.stop_propagation();
                    crate::haptic();
                    app.root_focus.focus(window, cx);
                    app.open_menu_at(press.clone(), event.position(), cx);
                }))
                .children(mark)
                .children(art)
                .child(div().flex().flex_col().min_w_0().child(title).child(artist)),
        )
        .children((!selecting).then(|| {
            Button::new(SharedString::from(more.clone()))
                .text()
                .size(px(TOUCH_TARGET))
                .p_0()
                .flex_shrink_0()
                .accessibility_label(text("common-song-options"))
                .child(glyph("more", 20., TEXT_SECONDARY))
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.root_focus.focus(window, cx);
                    app.dispatch(UiAction::Clicked { id: more.clone() }, cx);
                }))
        }))
}

/// A song dragged in edit mode: the handles of the rows as they were laid out, which row is
/// lifted and how far its pointer has gone from where it took it.
#[derive(Default)]
struct EditDrag {
    handles: Vec<(usize, Bounds<Pixels>)>,
    from: Option<usize>,
    start: f32,
    offset: f32,
}

/// The phone's rows in edit mode: a red button takes a song out, and the handle on the right,
/// dragged, moves it to where the pointer lets go.
fn edit_rows(view: Rc<PlaylistView>, window: &mut Window, cx: &mut Context<SurcoApp>) -> Div {
    let id = view.key.id;
    let count = view.count;
    let drag = window.use_keyed_state(
        SharedString::from(format!("playlist-edit:{id}")),
        cx,
        |_, _| Rc::new(RefCell::new(EditDrag::default())),
    );
    let drag = drag.read(cx).clone();
    drag.borrow_mut().handles.clear();
    let app_weak = cx.weak_entity();
    // One listener for the list: a drag that starts on a handle lifts its row until it is let go.
    let listener = drag.clone();
    let touch = canvas(
        |bounds, _, _| bounds,
        move |_, _, window, _| {
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let mut state = listener.borrow_mut();
                let y = f32::from(event.position.y);
                match event.phase {
                    TouchPhase::Started => {
                        let Some(&(index, _)) = state
                            .handles
                            .iter()
                            .find(|(_, handle)| handle.contains(&event.start_position))
                        else {
                            return;
                        };
                        window.prevent_default();
                        state.from = Some(index);
                        state.start = f32::from(event.start_position.y);
                        state.offset = 0.;
                        window.refresh();
                    }
                    TouchPhase::Moved => {
                        if state.from.is_some() {
                            state.offset = y - state.start;
                            window.refresh();
                        }
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        let Some(from) = state.from.take() else {
                            return;
                        };
                        let to = (from as f32 + ((y - state.start) / PHONE_ROW).round())
                            .clamp(0., count.saturating_sub(1) as f32)
                            as usize;
                        state.offset = 0.;
                        window.refresh();
                        if event.phase == TouchPhase::Ended && to != from {
                            let _ = app_weak.update(cx, |app, cx| {
                                app.dispatch(
                                    UiAction::Clicked {
                                        id: format!("edit-move:{from}:{to}"),
                                    },
                                    cx,
                                )
                            });
                        }
                    }
                }
            });
        },
    )
    .absolute()
    .inset_0();
    div()
        .relative()
        .w_full()
        .mb_4()
        .flex()
        .flex_col()
        .child(touch)
        .child(playlist_rows(view, RowLayout::Edit(drag), None, cx))
}

fn edit_row(
    index: usize,
    track: &Track,
    art: Div,
    drag: &Rc<RefCell<EditDrag>>,
    cx: &Context<SurcoApp>,
) -> Div {
    let lifted = drag.borrow().from == Some(index);
    let handles = drag.clone();
    let remove = Button::new(SharedString::from(format!("edit-remove:{index}")))
        .text()
        .size(px(TOUCH_TARGET))
        .p_0()
        .flex_shrink_0()
        .accessibility_label(text("mobile-select-remove"))
        .child(
            div()
                .size(px(24.))
                .rounded_full()
                .bg(rgb(0xF15E6C))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph("menu-delete", 14., 0xFFFFFF)),
        )
        .on_click(cx.listener(move |app, _, window, cx| {
            app.root_focus.focus(window, cx);
            app.dispatch(
                UiAction::Clicked {
                    id: format!("edit-remove:{index}"),
                },
                cx,
            );
        }));
    let grip = div()
        .relative()
        .w(px(48.))
        .h(px(PHONE_ROW))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .child(
            canvas(
                |bounds, _, _| bounds,
                move |_, bounds, window, _| {
                    let viewport = window.content_mask().bounds;
                    if bounds.intersects(&viewport) {
                        handles
                            .borrow_mut()
                            .handles
                            .push((index, bounds.intersect(&viewport)));
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .children((0..3).map(|_| {
            div()
                .w(px(20.))
                .h(px(2.))
                .rounded_full()
                .bg(rgb(TEXT_SECONDARY))
        }));
    let title = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .truncate()
                .text_color(rgb(TEXT_PRIMARY))
                .child(track.title.clone()),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .truncate()
                .child(track.artist.clone()),
        );
    div()
        .w_full()
        .h(px(PHONE_ROW))
        .px_1()
        .flex()
        .items_center()
        .gap_2()
        .when(lifted, |d| d.bg(rgb(0x2A2A2A)).rounded(px(8.)).shadow_md())
        .child(remove)
        .child(art)
        .child(title)
        .child(grip)
}

/// The heads of the columns over a rule. A sortable head's labels sort the rows, its duration
/// is a clock, and a right click on it opens the menu of the columns. A middle label is dragged
/// to move its column, and the boundaries between columns are dragged to resize them.
#[allow(clippy::too_many_arguments)]
fn head(
    cols: Columns,
    sort: Option<&TableSort>,
    table: &Table,
    hidden: HiddenColumns,
    drag: Option<(MiddleColumn, bool)>,
    prefix: &str,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let sortable = table.sortable;
    let group = SharedString::from(format!("thead:{prefix}"));
    let mut head = div()
        .relative()
        .h(px(36.))
        .px(px(ROW_PAD))
        .gap(px(cols.gap))
        .flex()
        .items_center()
        .text_sm()
        .text_color(rgb(TEXT_SECONDARY))
        .border_b_1()
        .border_color(rgba(0xFFFFFF1A))
        .group(group.clone())
        .when(cols.numbered, |d| {
            d.child(
                div()
                    .w(px(cols.index))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .child("#"),
            )
        })
        .child(head_cell(
            format!("{prefix}:title"),
            "title",
            cols.title,
            false,
            sort,
            sortable,
            text("common-title"),
            cx,
        ));
    for column in cols.order {
        let Some(width) = cols.middle(column) else {
            continue;
        };
        let (name, sort_key, label) = match column {
            MiddleColumn::Album => ("album", "album", text("common-album")),
            MiddleColumn::Date => ("date", "added", text("desktop-date-added")),
        };
        let grabbed = drag.is_some_and(|(dragged, _)| dragged == column);
        let id = format!("tracks:move:{name}");
        let cell = head_cell(
            format!("{prefix}:{name}"),
            sort_key,
            width,
            false,
            sort,
            sortable,
            label,
            cx,
        )
        .cursor_grab()
        .when(grabbed, |d| d.opacity(0.75))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                let position =
                    EnginePoint::new(f32::from(event.position.x), f32::from(event.position.y));
                app.dispatch(
                    UiAction::DragStarted {
                        id: id.clone(),
                        position,
                    },
                    cx,
                );
            }),
        );
        head = head.child(cell);
    }
    let length = glyph("clock", 16., TEXT_SECONDARY);
    head = head.child(if hidden.duration {
        div().w(px(cols.end)).flex_shrink_0().into_any_element()
    } else {
        // The clock stands over the rows' lengths, which the menu button's 16px and its 12px gap
        // keep off the slot's end; the ▾ takes the menu button's place.
        head_cell(
            format!("{prefix}:duration"),
            "duration",
            cols.end,
            true,
            sort,
            sortable,
            length,
            cx,
        )
        .pr(px(28.))
        .into_any_element()
    });
    // Every table with a head has the Columns menu, as Spotify's album and playlist pages do.
    {
        let albums = table.albums;
        let dates = table.dates;
        head = head.child(columns_button(
            format!("{prefix}:columns"),
            hidden,
            albums,
            dates,
            group.clone(),
            cx,
        ));
        head = head.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let items = columns_menu(hidden, albums, dates);
                menu::open_context(
                    app,
                    "tracks:columns".into(),
                    event.position,
                    items,
                    window,
                    cx,
                );
            }),
        );
    }
    // Each boundary sits in the middle of the gap between two neighbouring columns.
    let mut cells = vec![("title", cols.title)];
    cells.extend(cols.order.iter().filter_map(|&column| {
        let name = if column == MiddleColumn::Album {
            "album"
        } else {
            "date"
        };
        cols.middle(column).map(|width| (name, width))
    }));
    let mut edge = ROW_PAD
        + if cols.numbered {
            cols.index + cols.gap
        } else {
            0.
        };
    let mut boundaries = Vec::new();
    for (index, (name, width)) in cells.iter().enumerate() {
        edge += width;
        if let Some((next, _)) = cells.get(index + 1) {
            boundaries.push((format!("tracks:resize:{name}:{next}"), edge + cols.gap / 2.));
            edge += cols.gap;
        }
    }
    if let Some((column, true)) = drag {
        // A column passed over the other one lands on the far side of it.
        let x = if cols.order[0] == column {
            Some(edge + cols.gap / 2.)
        } else {
            boundaries.first().map(|(_, x)| *x)
        };
        head = head.children(x.map(drop_line));
    }
    head.children(
        boundaries
            .into_iter()
            .map(|(id, x)| resize_boundary(id, x, group.clone(), cx)),
    )
}

/// Spotify's ▾ at the head's right end, shown while the head is hovered: it opens the Columns
/// menu under itself.
fn columns_button(
    id: String,
    hidden: HiddenColumns,
    albums: bool,
    dates: bool,
    group: SharedString,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let painted = bounds.clone();
    div()
        .id(SharedString::from(id))
        .absolute()
        .right(px(ROW_PAD + 8. - 12.))
        .top(px(6.))
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .opacity(0.)
        .group_hover(group, |s| s.opacity(1.))
        .on_prepaint(move |rect, _, _| painted.set(rect))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |app, _, window, cx| {
            let items = columns_menu(hidden, albums, dates);
            menu::open_under(
                app,
                "tracks:columns".into(),
                bounds.get(),
                190.,
                items,
                window,
                cx,
            );
        }))
        .child(
            canvas(
                |_, _, _| {},
                |bounds, _, window, _| {
                    let (left, top) = (bounds.origin.x, bounds.origin.y);
                    let (right, middle, bottom) = (
                        left + bounds.size.width,
                        left + bounds.size.width / 2.,
                        top + bounds.size.height,
                    );
                    let mut path = PathBuilder::fill();
                    path.move_to(point(left, top));
                    path.line_to(point(right, top));
                    path.line_to(point(middle, bottom));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(TEXT_SECONDARY));
                    }
                },
            )
            .w(px(10.))
            .h(px(6.)),
        )
}

/// One head label: sortable labels turn the rows over on a click, and the one sorted by is green
/// with its caret.
#[allow(clippy::too_many_arguments)]
fn head_cell(
    id: String,
    key: &'static str,
    width: f32,
    end: bool,
    sort: Option<&TableSort>,
    sortable: bool,
    label: impl IntoElement,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let active = sort.filter(|sort| sort.key == key);
    let color = if active.is_some() {
        encore::TEXT_BRIGHT_ACCENT
    } else {
        TEXT_SECONDARY
    };
    div()
        .id(SharedString::from(id))
        .w(px(width))
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .items_center()
        .when(end, |d| d.justify_end())
        .gap_1()
        .text_color(rgb(color))
        .when(sortable, |d| {
            d.cursor_pointer()
                .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
                .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
                    // A press that travelled was a drag of the column, not a sort.
                    if let ClickEvent::Mouse(click) = event {
                        if (click.up.position.x - click.down.position.x).abs() > px(4.) {
                            return;
                        }
                    }
                    app.dispatch(
                        UiAction::Clicked {
                            id: format!("tracks:sort:{key}"),
                        },
                        cx,
                    );
                }))
        })
        .child(label)
        .children(active.map(|sort| caret(sort.descending)))
}

/// A filled triangle, 12px, pointing down when the rows run descending and up otherwise.
fn caret(descending: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (left, top) = (bounds.origin.x, bounds.origin.y);
            let (width, height) = (bounds.size.width, bounds.size.height);
            let (middle, right, bottom) = (left + width / 2., left + width, top + height);
            let mut path = PathBuilder::fill();
            if descending {
                path.move_to(point(left, top));
                path.line_to(point(right, top));
                path.line_to(point(middle, bottom));
            } else {
                path.move_to(point(middle, top));
                path.line_to(point(right, bottom));
                path.line_to(point(left, bottom));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(encore::TEXT_BRIGHT_ACCENT));
            }
        },
    )
    .size(px(12.))
    .flex_shrink_0()
}

/// The Columns menu: a heading, then each column that the table has, checked while shown.
fn columns_menu(hidden: HiddenColumns, albums: bool, dates: bool) -> Vec<menu::Item> {
    let mut items = vec![menu::Item::heading(text("desktop-columns"))];
    let choices = [
        (
            "tracks:column:album",
            text("common-album"),
            albums,
            hidden.album,
        ),
        (
            "tracks:column:date",
            text("desktop-date-added"),
            dates,
            hidden.date,
        ),
        (
            "tracks:column:duration",
            text("desktop-duration"),
            true,
            hidden.duration,
        ),
    ];
    for (id, label, _, put_away) in choices.into_iter().filter(|(_, _, present, _)| *present) {
        items.push(
            menu::Item::new(
                label,
                move |app: &mut SurcoApp, cx: &mut Context<SurcoApp>| {
                    app.dispatch(UiAction::Clicked { id: id.into() }, cx);
                },
            )
            .checkbox(!put_away),
        );
    }
    items
}

/// One track of the table: its place (or play), the cover and title, the album and date added
/// beside it, and its length, with the like and the menu under the pointer. A click selects it,
/// a double click plays it, and a click on its place plays or pauses it.
#[allow(clippy::too_many_arguments)]
fn track_row(
    row_id: String,
    index: usize,
    track: &Track,
    art: Option<Div>,
    added: Option<String>,
    cols: Columns,
    joined: (bool, bool),
    state: &State,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    let group_id: SharedString = format!("tr:{row_id}").into();
    let is_current = is_current_track(state, &track.id);
    let is_playing = state.player.playing;
    let is_liked = state.is_liked(&track.id);
    let menu_open = state.menu.as_deref() == Some(row_id.as_str());
    // A multi-selection highlights its picked rows alone; otherwise the one clicked row.
    let picked = match state.selecting.as_ref() {
        Some(rows) => rows.iter().any(|picked| *picked == row_id),
        None => state.selected_row.as_deref() == Some(row_id.as_str()),
    };
    let selected = menu_open || picked;
    let detail_color = if menu_open {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    let title_color = if is_current {
        rgb(encore::TEXT_BRIGHT_ACCENT)
    } else {
        rgb(TEXT_PRIMARY)
    };

    // The place turns into play (or pause, on the song that sounds) under the pointer, and a
    // click on it plays or pauses at once, as Spotify's does.
    let toggle_id = row_id.clone();
    let index_cell = div()
        .id(SharedString::from(format!("track-toggle:{row_id}")))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |app, _, _, cx| {
            cx.stop_propagation();
            app.dispatch(
                UiAction::Clicked {
                    id: toggle_id.clone(),
                },
                cx,
            );
        }))
        .cursor_pointer()
        .relative()
        .w(px(cols.index))
        .h_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .group_hover(group_id.clone(), |s| s.opacity(0.))
                .child(if is_current && is_playing {
                    playing_bars(&row_id, state.motion).into_any_element()
                } else {
                    div()
                        .text_sm()
                        .text_color(if is_current {
                            rgb(encore::TEXT_BRIGHT_ACCENT)
                        } else {
                            rgb(detail_color)
                        })
                        .child(format!("{}", index + 1))
                        .into_any_element()
                }),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_end()
                .opacity(0.)
                .group_hover(group_id.clone(), |s| s.opacity(1.))
                .child(glyph(
                    if is_current && is_playing {
                        "pause"
                    } else {
                        "play"
                    },
                    16.,
                    TEXT_PRIMARY,
                )),
        );

    let artist_action = format!("do:artist:{row_id}");
    let album_action = format!("do:album:{row_id}");
    let title_cell = div()
        .w(px(cols.title))
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(12.))
        .children(art)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_base()
                        .text_color(title_color)
                        .truncate()
                        .child(track.title.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .when(track.explicit, |d| d.child(explicit_badge()))
                        .child(
                            div()
                                .id(SharedString::from(format!("row-artist:{row_id}")))
                                .min_w_0()
                                .text_sm()
                                .text_color(rgb(detail_color))
                                .group_hover(group_id.clone(), |s| s.text_color(rgb(TEXT_PRIMARY)))
                                .hover(|s| s.underline())
                                .cursor_pointer()
                                .truncate()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.dispatch(
                                        UiAction::Clicked {
                                            id: artist_action.clone(),
                                        },
                                        cx,
                                    );
                                }))
                                .child(track.artist.clone()),
                        ),
                ),
        );

    let album = cols.album.map(|width| {
        let linked = track.album_id.is_some();
        div()
            .id(SharedString::from(format!("row-album:{row_id}")))
            .w(px(width))
            .min_w_0()
            .flex_shrink_0()
            .text_sm()
            .text_color(rgb(detail_color))
            .truncate()
            .group_hover(group_id.clone(), |s| s.text_color(rgb(TEXT_PRIMARY)))
            .when(linked, |d| {
                d.cursor_pointer()
                    .hover(|s| s.underline())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.dispatch(
                            UiAction::Clicked {
                                id: album_action.clone(),
                            },
                            cx,
                        );
                    }))
            })
            .child(track.album.clone().unwrap_or_default())
    });
    let date = cols.date.map(|width| {
        div()
            .w(px(width))
            .min_w_0()
            .flex_shrink_0()
            .text_sm()
            .text_color(rgb(detail_color))
            .truncate()
            .group_hover(group_id.clone(), |s| s.text_color(rgb(TEXT_PRIMARY)))
            .child(added.unwrap_or_default())
    });

    let like_id = format!("do:like:{row_id}");
    let more_id = format!("more:{row_id}");
    let like_tip = if is_liked {
        text("desktop-remove-like")
    } else {
        text("common-like")
    };
    let like = div()
        .id(SharedString::from(format!("track-like-control:{row_id}")))
        .when(!is_liked && !menu_open, |d| {
            d.invisible().group_hover(group_id.clone(), |s| s.visible())
        })
        .child(crate::icons::icon_btn(
            like_id,
            if is_liked {
                "added-circle"
            } else {
                "add-circle"
            },
            like_tip,
            16.,
            28.,
            is_liked,
            false,
            cx,
        ));
    let more = div()
        .id(SharedString::from(format!("track-more-control:{row_id}")))
        .when(!menu_open, |d| {
            d.invisible().group_hover(group_id.clone(), |s| s.visible())
        })
        .child(
            div()
                .id(SharedString::from(format!("more-btn:{row_id}")))
                .size(px(28.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(menu_open, |d| d.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
                .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
                .when(!crate::ui::mobile_layout(), |d| {
                    d.tooltip(crate::icons::spotify_tip(
                        text("common-song-options").into(),
                    ))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        app.open_menu_at(more_id.clone(), event.position, cx);
                    }),
                )
                .child(glyph("more", 16., detail_color)),
        );
    // The buttons are the row's own: a click on them neither selects nor plays the row.
    let end = div()
        .id(SharedString::from(format!("track-end:{row_id}")))
        .w(px(cols.end))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(12.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(like)
        .when(cols.end > END_BUTTONS, |d| {
            d.child(
                div()
                    .w(px(LENGTH_WIDTH))
                    .flex_shrink_0()
                    .text_right()
                    .text_sm()
                    .text_color(rgb(detail_color))
                    .child(track_duration(track.duration_ms)),
            )
        })
        .child(more);

    // The middle columns in the order the table shows them.
    let (mut album, mut date) = (
        album.map(IntoElement::into_any_element),
        date.map(IntoElement::into_any_element),
    );
    let middle: Vec<AnyElement> = cols
        .order
        .into_iter()
        .filter_map(|column| match column {
            MiddleColumn::Album => album.take(),
            MiddleColumn::Date => date.take(),
        })
        .collect();
    let click_id = row_id.clone();
    let press_id = row_id.clone();
    let select_id = format!("select:{row_id}");
    let range_id = format!("select-range:{row_id}");
    let more_id = format!("select-more:{row_id}");
    let context_id = format!("more:{row_id}");
    div()
        .id(SharedString::from(format!("track-row:{row_id}")))
        // The page's own press lets the selection go; a press on a row keeps it for Shift and Ctrl.
        // A plain press on a page's row also starts a drag-to-select from it (see `marquee_layer`).
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let modifiers = event.modifiers;
                let plain =
                    !(modifiers.shift || modifiers.control || modifiers.platform || modifiers.alt);
                if plain && press_id.starts_with("page-track:") && !crate::ui::mobile_layout() {
                    app.marquee = Some(press_id.clone());
                    app.dispatch(
                        UiAction::Clicked {
                            id: format!("select:{press_id}"),
                        },
                        cx,
                    );
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                app.open_menu_at(context_id.clone(), event.position, cx);
            }),
        )
        .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
            // A double click plays the row; the click before it has already selected it. Shift
            // picks the rows up to this one, and Ctrl or Cmd toggles it.
            let modifiers = event.modifiers();
            let id = if event.click_count() >= 2 {
                click_id.clone()
            } else if modifiers.shift {
                range_id.clone()
            } else if modifiers.control || modifiers.platform {
                more_id.clone()
            } else if !modifiers.alt
                && select_id.starts_with("select:page-track:")
                && !crate::ui::mobile_layout()
            {
                // The press already selected it; a drag let go back on this row keeps its range.
                return;
            } else {
                select_id.clone()
            };
            app.dispatch(UiAction::Clicked { id }, cx);
        }))
        .group(group_id)
        .h(px(encore::ROW_HEIGHT))
        .w_full()
        .flex_shrink_0()
        .px(px(ROW_PAD))
        .gap(px(cols.gap))
        .border_1()
        .border_color(transparent_black())
        .rounded(px(CONTROL_RADIUS))
        .when(picked && joined.0, |d| d.rounded_t(px(0.)))
        .when(picked && joined.1, |d| d.rounded_b(px(0.)))
        .when(selected, |d| {
            d.bg(rgba(encore::ROW_SELECTED_BG))
                .border_0()
                .py(px(1.))
                .px(px(ROW_PAD + 1.))
        })
        .when(!selected, |d| {
            d.hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        })
        .flex()
        .items_center()
        .children(cols.numbered.then_some(index_cell))
        .child(title_cell)
        .children(middle)
        .child(end)
}

/// The label for when a track was added: "May 13, 2026" (Spanish "13 may 2026"), or "3 days
/// ago" for the week before. None when the time is not known.
fn added_label(at: u64, now: u64) -> Option<String> {
    if let Some(days) = age_in_days(at, now) {
        return Some(localized!("desktop-added-days-ago", days = days));
    }
    let (year, month, day) = calendar(at)?;
    let month = text(&format!("desktop-month-{month}"));
    Some(localized!(
        "desktop-added-date",
        month = month,
        day = day as usize,
        year = year as usize
    ))
}

/// The days since a track was added, while that is under a week; a day at least.
fn age_in_days(at: u64, now: u64) -> Option<usize> {
    let age = now.saturating_sub(at);
    (age < 7 * SECONDS_PER_DAY).then(|| (age / SECONDS_PER_DAY).max(1) as usize)
}

/// The day of a unix time, in UTC, as (year, month, day).
fn calendar(at: u64) -> Option<(i32, u32, u32)> {
    let when = chrono::DateTime::from_timestamp(at as i64, 0)?;
    Some((when.year(), when.month(), when.day()))
}

/// The section that finds songs for the playlist: a search field, and the answers with "Add".
fn find_section(
    app: &mut SurcoApp,
    id: u64,
    compact: bool,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let query = app.bridge.state.playlist_find_query.clone();
    let input = app.text_input(
        "pl-find-query",
        &query,
        text("desktop-find-placeholder"),
        window,
        cx,
    );
    let found: Vec<Track> = app
        .bridge
        .state
        .playlist_find_found
        .iter()
        .take(FIND_LIMIT)
        .cloned()
        .collect();

    let mut title_row = div().flex().items_center().justify_between().child(
        div()
            .text_size(px(24.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_PRIMARY))
            .child(text("desktop-find-title")),
    );
    title_row = title_row.child(tip_at(
        div()
            .id("pl-find-close")
            .group("pl-find-close")
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(
                    UiAction::Clicked {
                        id: "pl-find-close".into(),
                    },
                    cx,
                );
            }))
            .child(
                glyph("close", 24., TEXT_SECONDARY)
                    .group_hover("pl-find-close", |s| s.text_color(rgb(TEXT_PRIMARY))),
            ),
        "tip:pl-find-close",
        text("common-close"),
        Placement::Bottom,
    ));

    let field = div()
        .w_full()
        .max_w(px(766.))
        .h(px(40.))
        .px_3()
        .gap_2()
        .flex()
        .items_center()
        .rounded(px(encore::RADIUS_BASE))
        .bg(rgba(0xFFFFFF1A))
        .child(glyph("search", 16., TEXT_SECONDARY))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(rgb(TEXT_PRIMARY))
                .child(Input::new(&input).appearance(false)),
        )
        .when(!query.is_empty(), |d| {
            d.child(
                div()
                    .id("pl-find-clear")
                    .group("pl-find-clear")
                    .flex_shrink_0()
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(
                            UiAction::InputChanged {
                                id: "pl-find-query".into(),
                                value: String::new(),
                            },
                            cx,
                        );
                    }))
                    .child(
                        glyph("close", 16., TEXT_SECONDARY)
                            .group_hover("pl-find-clear", |s| s.text_color(rgb(TEXT_PRIMARY))),
                    ),
            )
        });

    let mut results = div().flex().flex_col();
    for (index, track) in found.iter().enumerate() {
        let art = app.cover(track.artwork_url.as_deref());
        results = results.child(
            div()
                .h(px(64.))
                .px_4()
                .gap_4()
                .rounded(px(CONTROL_RADIUS))
                .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
                .flex()
                .items_center()
                .child(
                    div()
                        .when(!compact, |d| d.w(relative(0.55)))
                        .when(compact, |d| d.flex_1())
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_4()
                        .child(cover(art, px(40.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_base()
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .truncate()
                                        .child(track.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(TEXT_SECONDARY))
                                        .truncate()
                                        .child(track.artist.clone()),
                                ),
                        ),
                )
                .when(!compact, |d| {
                    d.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(rgb(TEXT_SECONDARY))
                            .truncate()
                            .child(track.album.clone().unwrap_or_default()),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("pl-find-add:{id}:{index}")))
                        .h(px(32.))
                        .px_4()
                        .flex()
                        .items_center()
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(0x7C7C7C))
                        .hover(|s| s.border_color(rgb(TEXT_PRIMARY)))
                        .cursor_pointer()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT_PRIMARY))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.dispatch(
                                UiAction::Clicked {
                                    id: format!("pl-find-add:{id}:{index}"),
                                },
                                cx,
                            );
                        }))
                        .child(text("common-recommended-add")),
                ),
        );
    }

    div()
        .mt_4()
        .pt_4()
        .border_t_1()
        .border_color(rgba(0xFFFFFF1A))
        .flex()
        .flex_col()
        .gap_4()
        .child(title_row)
        .child(field)
        .child(results)
}

/// The "Recommended" songs under the playlist, with their add buttons.
/// The phone's recommendations in Spotify's layout: a heading, 56px rows with a ⊕ to add each, and
/// a white "Refresh" pill under them.
fn suggested_phone(app: &mut SurcoApp, suggestions: &[Track], cx: &mut Context<SurcoApp>) -> Div {
    let mut list = div().flex().flex_col();
    for (index, track) in suggestions.iter().take(10).enumerate() {
        let art = cover(app.cover(track.artwork_url.as_deref()), px(48.)).flex_shrink_0();
        let add = format!("suggested-add:{index}");
        let add_button = Button::new(SharedString::from(add.clone()))
            .text()
            .size(px(TOUCH_TARGET))
            .p_0()
            .flex_shrink_0()
            .accessibility_label(text("common-recommended-add"))
            .child(glyph("add-circle", 24., TEXT_PRIMARY))
            .on_click(cx.listener(move |app, _, window, cx| {
                app.root_focus.focus(window, cx);
                app.dispatch(UiAction::Clicked { id: add.clone() }, cx);
            }));
        list = list.child(
            div()
                .h(px(56.))
                .flex()
                .items_center()
                .gap_3()
                .child(art)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_color(rgb(TEXT_PRIMARY))
                                .child(track.title.clone()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT_SECONDARY))
                                .truncate()
                                .child(track.artist.clone()),
                        ),
                )
                .child(add_button),
        );
    }
    let refresh = div()
        .id("suggested-refresh")
        .h(px(36.))
        .px_4()
        .rounded_full()
        .bg(rgb(0xFFFFFF))
        .flex()
        .items_center()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x000000))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, window, cx| {
            app.root_focus.focus(window, cx);
            app.dispatch(
                UiAction::Clicked {
                    id: "suggested-refresh".to_owned(),
                },
                cx,
            );
        }))
        .child(text("mobile-refresh"));
    div()
        .pt_4()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(text("mobile-recommended")),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .child(text("common-recommended-detail")),
        )
        .child(list)
        .child(div().pt_2().flex().justify_center().child(refresh))
}

fn suggested(app: &mut SurcoApp, suggestions: &[Track], cx: &mut Context<SurcoApp>) -> Div {
    if mobile_layout() {
        return suggested_phone(app, suggestions, cx);
    }
    let mut list = div().flex().flex_col().gap_1();
    for (index, track) in suggestions.iter().take(10).enumerate() {
        let art = app.cover(track.artwork_url.as_deref());
        list = list.child(
            div()
                .h(px(52.))
                .px_3()
                .rounded(px(CONTROL_RADIUS))
                .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
                .flex()
                .items_center()
                .gap_3()
                .child(cover(art, px(40.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(track.title.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_SECONDARY))
                                .truncate()
                                .child(track.artist.clone()),
                        ),
                )
                .child(button(
                    format!("suggested-add:{index}"),
                    text("common-recommended-add"),
                    cx,
                )),
        );
    }
    div()
        .pt_4()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_heading(text("common-recommended")))
                .child(button("suggested", text("common-recommended-refresh"), cx)),
        )
        .child(list)
}

#[cfg(test)]
mod tests {
    use surco_engine::state::{MiddleColumn, TableColumns, TITLE_MIN_WIDTH};

    use gpui_kit::{point, px, size, Bounds};

    use super::{
        age_in_days, calendar, columns, edge_speed, row_at, row_window, Shown, COVER_PREFETCH,
        NARROW_TABLE, OVERSCAN, ROW_PAD,
    };

    #[test]
    fn a_drag_picks_the_row_under_the_pointer_clamped_to_the_table() {
        // Rows of 60 from y = 100: the first spans 100..160, the second 160..220.
        assert_eq!(row_at(105., 100., 60., 10), Some(0));
        assert_eq!(row_at(165., 100., 60., 10), Some(1));
        assert_eq!(row_at(-500., 100., 60., 10), Some(0));
        assert_eq!(row_at(1e6, 100., 60., 10), Some(9));
        assert_eq!(row_at(105., 100., 60., 0), None);
    }

    #[test]
    fn the_page_scrolls_only_near_its_edges_and_faster_further_out() {
        assert_eq!(edge_speed(300., 0., 600.), 0.);
        assert!(edge_speed(10., 0., 600.) < 0.);
        assert!(edge_speed(590., 0., 600.) > 0.);
        assert!(edge_speed(-1000., 0., 600.) < edge_speed(-10., 0., 600.));
        assert_eq!(edge_speed(-1000., 0., 600.), -42.);
    }

    #[test]
    fn a_deep_scroll_builds_only_visible_rows_with_overscan() {
        let count = 10_000;
        let height = 60.;
        let bounds = |top, tall| Bounds::new(point(px(0.), px(top)), size(px(400.), px(tall)));
        let viewport = bounds(0., 600.);
        let rows = |top, overscan| {
            row_window(
                bounds(top, height * count as f32),
                viewport,
                height,
                count,
                overscan,
            )
        };
        assert_eq!(rows(-300_030., OVERSCAN), 4_997..5_014);
        assert_eq!(rows(-599_400., OVERSCAN), 9_987..10_000);
        assert_eq!(rows(800., OVERSCAN), 0..0);
        assert_eq!(rows(800., COVER_PREFETCH), 0..9);
        assert_eq!(rows(-601_000., COVER_PREFETCH), count..count);
    }

    #[test]
    fn album_and_date_leave_a_narrow_table() {
        let all = |width| Shown {
            album: width >= NARROW_TABLE,
            date: width >= NARROW_TABLE,
            duration: true,
        };
        for width in [352., 466., NARROW_TABLE, 900., 1200.] {
            let cols = columns(width, true, all(width), TableColumns::default());
            let mut filled = 2. * ROW_PAD + cols.index + cols.title + cols.end;
            filled += cols.album.unwrap_or_default() + cols.date.unwrap_or_default();
            let cells = 3 + usize::from(cols.album.is_some()) + usize::from(cols.date.is_some());
            filled += cols.gap * (cells - 1) as f32;
            assert!((filled - width).abs() < 0.01, "{filled} at {width}");
            assert_eq!(cols.album.is_some(), width >= NARROW_TABLE);
            assert!(cols.title >= 120.);
        }
        let wide = columns(1200., true, all(1200.), TableColumns::default());
        assert!(
            wide.title > wide.album.unwrap()
                && (wide.album.unwrap() - wide.date.unwrap()).abs() < 1e-3
        );
    }

    #[test]
    fn a_put_away_column_gives_its_room_to_the_title() {
        let shown = Shown {
            album: true,
            date: true,
            duration: true,
        };
        let hidden = Shown {
            album: false,
            date: true,
            duration: true,
        };
        let before = columns(1000., true, shown, TableColumns::default());
        let after = columns(1000., true, hidden, TableColumns::default());
        assert!(after.album.is_none() && after.title > before.title);
        let no_length = columns(
            1000.,
            true,
            Shown {
                duration: false,
                ..shown
            },
            TableColumns::default(),
        );
        assert!(no_length.end < before.end && no_length.title > before.title);
    }

    #[test]
    fn a_dragged_width_is_the_middle_column_and_the_title_takes_the_rest() {
        let shown = Shown {
            album: true,
            date: true,
            duration: true,
        };
        let widths = TableColumns {
            album_width: 240.,
            ..TableColumns::default()
        };
        let base = columns(1000., true, shown, TableColumns::default());
        let wider = columns(1000., true, shown, widths);
        assert_eq!(wider.album, Some(240.));
        assert!((base.title - wider.title - 60.).abs() < 1e-3);
    }

    #[test]
    fn the_order_of_the_middle_columns_is_the_order_they_show_in() {
        let shown = Shown {
            album: true,
            date: true,
            duration: true,
        };
        let order = TableColumns {
            order: [MiddleColumn::Date, MiddleColumn::Album],
            ..TableColumns::default()
        };
        assert_eq!(
            columns(1000., true, shown, order).order,
            [MiddleColumn::Date, MiddleColumn::Album]
        );
    }

    #[test]
    fn the_title_keeps_its_minimum_by_shrinking_the_middle_columns() {
        let shown = Shown {
            album: true,
            date: true,
            duration: true,
        };
        let wide_middle = TableColumns {
            album_width: 400.,
            date_width: 400.,
            ..TableColumns::default()
        };
        let cols = columns(900., true, shown, wide_middle);
        assert!(cols.title >= TITLE_MIN_WIDTH - 0.01);
        assert!((cols.album.unwrap() - cols.date.unwrap()).abs() < 1e-3);
    }

    #[test]
    fn a_track_is_dated_by_the_week_then_by_its_day() {
        // 2026-05-13 00:00 UTC.
        let added = 1_778_630_400;
        assert_eq!(age_in_days(added, added + 90_000), Some(1));
        assert_eq!(age_in_days(added, added + 3 * 86_400), Some(3));
        assert_eq!(age_in_days(added, added + 30 * 86_400), None);
        assert_eq!(calendar(added), Some((2026, 5, 13)));
    }
}
