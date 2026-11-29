//! Shared track options for the row ellipsis and the secondary mouse button.

use gpui_kit::component::input::{InputEvent, InputState};
use surco_engine::state::Playlist;

use super::*;

const WIDTH: f32 = 256.;
const MARGIN: f32 = 4.;
const PADDING: f32 = 4.;
const ROW: f32 = 40.;
const DIVIDER: f32 = 9.;
const VISIBLE_PLAYLISTS: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flyout {
    Playlist,
    Sleep,
    Share,
}

impl Flyout {
    fn label(self) -> &'static str {
        match self {
            Self::Playlist => text("desktop-add-to-playlist"),
            Self::Sleep => text("desktop-sleep"),
            Self::Share => match i18n::current() {
                i18n::Language::English => "Share",
                i18n::Language::Spanish => "Compartir",
            },
        }
    }
}

struct FlyoutState {
    open: Option<Flyout>,
    anchor_y: f32,
    search: Entity<InputState>,
    _changes: Subscription,
}

pub(super) fn track_menu_position(
    vp_w: f32,
    vp_h: f32,
    anchor: Option<(f32, f32)>,
    width: f32,
    height: f32,
) -> (f32, f32) {
    let (x, y) = anchor.unwrap_or(((vp_w - width) / 2., (vp_h - height) / 2.));
    (fit(x, vp_w, width), fit(y, vp_h, height))
}

fn fit(position: f32, viewport: f32, size: f32) -> f32 {
    position.clamp(MARGIN, (viewport - size - MARGIN).max(MARGIN))
}

pub(super) fn flyout_left(menu_left: f32, width: f32, viewport: f32) -> Option<f32> {
    let right = menu_left + width;
    if right + width <= viewport - MARGIN {
        Some(right)
    } else if menu_left - width >= MARGIN {
        Some(menu_left - width)
    } else {
        None
    }
}

pub(super) fn matching_playlists<'a>(
    playlists: &'a [Playlist],
    query: &str,
) -> impl Iterator<Item = &'a Playlist> {
    let query = query.trim().to_lowercase();
    playlists.iter().filter(move |p| p.name.to_lowercase().contains(&query))
}

pub(super) fn can_remove_from_playlist(state: &State, row: &str) -> bool {
    matches!(state.page, Page::Playlist(_))
        && row.starts_with("page-track:")
        && state.track_at(row).is_some()
}

#[derive(Clone, Copy)]
pub(super) enum FlyoutAction {
    Sleep(&'static str),
    ShareDialog,
    CopyLink,
}

pub(super) fn flyout_actions(action: FlyoutAction, row: &str) -> Vec<String> {
    match action {
        FlyoutAction::Sleep(id) => vec!["menu-close".into(), id.into()],
        FlyoutAction::ShareDialog => vec![format!("do:share:{row}")],
        // Reuse the engine's link selection and clipboard effect without showing the dialog.
        FlyoutAction::CopyLink => vec![format!("do:share:{row}"), "share-copy".into(), "share-close".into()],
    }
}

pub(super) fn render(app: &SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let row = state.menu.as_deref().expect("track overlay requires a row");
    let track = state.track_at(row);
    let liked = track.is_some_and(|t| state.is_liked(&t.id));
    let saved = track.is_some_and(|t| state.is_saved(&t.id));
    let has_album = track.is_some_and(|t| t.album_id.is_some());
    let in_playlist = can_remove_from_playlist(state, row);
    let anchor = app.menu_anchor.map(|p| (f32::from(p.x), f32::from(p.y)));
    let vp = window.viewport_size();
    let (vp_w, vp_h) = (f32::from(vp.width), f32::from(vp.height));
    let width = WIDTH.min((vp_w - 2. * MARGIN).max(0.));
    let available_height = (vp_h - 2. * MARGIN).max(0.);
    let height = (2. * PADDING
        + ROW * (8 + usize::from(has_album) + usize::from(in_playlist)) as f32
        + DIVIDER * (2 + usize::from(in_playlist)) as f32)
        .min(available_height);
    let (left, top) = track_menu_position(vp_w, vp_h, anchor, width, height);
    let adjacent_left = flyout_left(left, width, vp_w);
    let adjacent = adjacent_left.is_some();

    // Search belongs to this mounted menu, not the library search or playback state.
    let parent = cx.entity().downgrade();
    let flyout = window.use_keyed_state(
        SharedString::from(format!("track-menu-flyout:{row}")),
        cx,
        |window, cx| {
            let placeholder = match i18n::current() {
                i18n::Language::English => "Find a playlist",
                i18n::Language::Spanish => "Buscar una playlist",
            };
            let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            let changes = cx.subscribe(&search, move |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let _ = parent.update(cx, |_, cx| cx.notify());
                }
            });
            FlyoutState { open: None, anchor_y: 0., search, _changes: changes }
        },
    );
    let open = flyout.read(cx).open;

    let dismiss = |app: &mut SurcoApp, _: &MouseDownEvent, _: &mut Window, cx: &mut Cx<'_>| {
        cx.stop_propagation();
        app.dispatch(UiAction::Clicked { id: "menu-close".into() }, cx);
    };
    let mut overlay = div().absolute().inset_0().child(
        div().id("track-menu-backdrop").absolute().inset_0().occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss)),
    );

    if open.is_none() || adjacent {
        let points_left = adjacent_left.is_some_and(|x| x < left);
        let trigger = |kind: Flyout, id, icon, cx: &mut Cx<'_>| {
            let hover = flyout.clone();
            let click = flyout.clone();
            menu_row(id, icon, TEXT_SECONDARY, kind.label())
                .child(div().ml_auto().flex_shrink_0().child(glyph(
                    if points_left { "chevron-left" } else { "caret-right" },
                    11.,
                    TEXT_PRIMARY,
                )))
                .when(open == Some(kind), |el| el.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
                .on_hover(cx.listener(move |_, entered: &bool, window, cx| {
                    if adjacent && *entered {
                        open_at_pointer(&hover, kind, window, cx);
                    }
                }))
                .on_click(cx.listener(move |_, _, window, cx| open_at_pointer(&click, kind, window, cx)))
        };
        let action = |verb, icon, color, label, cx: &mut Cx<'_>| {
            let flyout = flyout.clone();
            action_row(format!("do:{verb}:{row}"), icon, color, label, cx)
                .on_hover(cx.listener(move |_, entered: &bool, _, cx| {
                    if *entered {
                        set_open(&flyout, None, 0., cx);
                    }
                }))
        };
        let liked_row = div()
            .id(SharedString::from(format!("do:like:{row}")))
            .w_full()
            .h(px(ROW))
            .flex_shrink_0()
            .px_3()
            .rounded(px(encore::RADIUS_SM))
            .hover(|el| el.bg(rgba(encore::BACKGROUND_TINTED_BASE)).text_color(rgb(TEXT_PRIMARY)))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_3()
            .text_sm()
            .text_color(rgba(0xFFFFFFE6))
            .on_hover(cx.listener({
                let flyout = flyout.clone();
                move |_, entered: &bool, _, cx| {
                    if *entered {
                        set_open(&flyout, None, 0., cx);
                    }
                }
            }))
            .on_click(cx.listener({
                let id = format!("do:like:{row}");
                move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: id.clone() }, cx)
            }))
            .child(if liked {
                div().flex_shrink_0().child(glyph("added-circle", 16., ACCENT))
            } else {
                div()
                    .size(px(16.))
                    .flex_shrink_0()
                    .rounded(px(2.))
                    .bg(linear_gradient(
                        135.0,
                        linear_color_stop(rgb(0x450AF5), 0.0),
                        linear_color_stop(rgb(0xC4EFD9), 1.0),
                    ))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph("heart-fill", 9., TEXT_PRIMARY))
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(if liked { text("desktop-remove-like") } else { text("common-like") }),
            );
        let rows = column().gap_0()
            .child(trigger(Flyout::Playlist, "track-add-to-playlist", "plus", cx))
            .child(liked_row)
            .child(action("queue", "queue-add", TEXT_SECONDARY, text("desktop-add-to-queue"), cx))
            .child(action("next", "next", TEXT_SECONDARY, text("desktop-play-next"), cx))
            .child(separator())
            .child(action(if saved { "unsave" } else { "save" },
                if saved { "downloaded" } else { "download-circle" },
                if saved { ACCENT } else { TEXT_SECONDARY },
                if saved { text("desktop-remove-download") } else { text("desktop-download-offline") }, cx))
            .child(action("artist", "profile", TEXT_SECONDARY, text("desktop-go-to-artist"), cx))
            .when(has_album, |el| el.child(action("album", "disc", TEXT_SECONDARY, text("desktop-go-to-album"), cx)))
            .child(separator())
            .child(trigger(Flyout::Sleep, "track-sleep-timer", "sleep-timer", cx))
            .child(trigger(Flyout::Share, "track-share", "share-2", cx))
            .when(in_playlist, |el| el.child(separator()).child(action("remove", "close", TEXT_SECONDARY,
                text("desktop-remove-from-playlist"), cx)));
        overlay = overlay.child(fade_in(
            card("track-menu-popover", left, top, width, height)
                .child(scroll_card("track-menu-scroll", height, rows)),
            "anim:track-menu",
            state.motion,
            true,
        ));
    }

    if let Some(kind) = open {
        let back = flyout.clone();
        let rows = column().gap_0().when(!adjacent, |el| {
            el.child(menu_row("track-menu-back", "chevron-left", TEXT_SECONDARY, kind.label())
                .on_click(cx.listener(move |_, _, _, cx| set_open(&back, None, 0., cx))))
        });
        let back_height = if adjacent { 0. } else { ROW };
        let (rows, content_height) = match kind {
            Flyout::Playlist => playlist_rows(state, row, rows, back_height, available_height, &flyout, cx),
            Flyout::Sleep => {
                let options = sleep_options();
                let height = ROW * options.len() as f32;
                (rows.children(options.map(|(id, label)| {
                    flyout_action_row(id, "clock", label, FlyoutAction::Sleep(id), row, cx)
                })), height)
            }
            Flyout::Share => (
                rows.child(flyout_action_row("track-share-copy", "external-link", text("desktop-copy-link"), FlyoutAction::CopyLink, row, cx))
                    .child(flyout_action_row("track-share-dialog", "share-2", text("common-share-song"), FlyoutAction::ShareDialog, row, cx)),
                2. * ROW,
            ),
        };
        let flyout_height = (2. * PADDING + back_height + content_height).min(available_height);
        let flyout_top = if adjacent { flyout.read(cx).anchor_y } else { top };
        overlay = overlay.child(
            card("track-menu-flyout", adjacent_left.unwrap_or(left), fit(flyout_top, vp_h, flyout_height), width, flyout_height)
                .child(scroll_card("track-menu-flyout-scroll", flyout_height, rows)),
        );
    }
    overlay
}

fn playlist_rows(
    state: &State,
    row: &str,
    rows: Div,
    back_height: f32,
    available_height: f32,
    flyout: &Entity<FlyoutState>,
    cx: &mut Cx<'_>,
) -> (Div, f32) {
    let search = flyout.read(cx).search.clone();
    let query = search.read(cx).value();
    let playlists = matching_playlists(&state.collection.playlists, &query);
    // Size from the unfiltered list so typing doesn't move the focused input.
    let fixed_height = 2. * PADDING + back_height + 2. * ROW + DIVIDER;
    let list_height = (ROW * state.collection.playlists.len().min(VISIBLE_PLAYLISTS) as f32)
        .min((available_height - fixed_height).max(0.));
    let mut rows = rows
        .child(
            div()
                .h(px(ROW))
                .px_1()
                .py_1()
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(
                    div()
                        .w_full()
                        .h(px(32.))
                        .px_2p5()
                        .rounded(px(encore::RADIUS_BASE))
                        .bg(rgba(encore::BACKGROUND_TINTED_BASE))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(glyph("search", 16., TEXT_SECONDARY))
                        .child(div().flex_1().min_w_0().child(Input::new(&search).appearance(false))),
                ),
        )
        .child(action_row(format!("do:add-new:{row}"), "plus", TEXT_SECONDARY, text("desktop-new-playlist"), cx));
    if list_height > 0. {
        rows = rows.child(separator()).child(
            div()
                .id("track-playlist-results")
                .h(px(list_height))
                .overflow_y_scrollbar()
                .children(playlists.map(|p| {
                    action_row(format!("do:add-{}:{row}", p.id), "music", TEXT_SECONDARY, p.name.clone(), cx)
                })),
        );
    }
    let separator_height = if list_height > 0. { DIVIDER } else { 0. };
    (rows, 2. * ROW + separator_height + list_height)
}

fn open_at_pointer(flyout: &Entity<FlyoutState>, kind: Flyout, window: &Window, cx: &mut Cx<'_>) {
    // Keep the flyout alongside the trigger even when the main list has scrolled.
    let y = f32::from(window.mouse_position().y) - ROW / 2.;
    set_open(flyout, Some(kind), y, cx);
}

fn set_open(flyout: &Entity<FlyoutState>, open: Option<Flyout>, anchor_y: f32, cx: &mut Cx<'_>) {
    if flyout.read(cx).open != open {
        flyout.update(cx, |state, _| {
            state.open = open;
            state.anchor_y = anchor_y;
        });
        cx.notify();
    }
}

fn card(id: &'static str, left: f32, top: f32, width: f32, height: f32) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .h(px(height))
        .rounded(px(encore::RADIUS_BASE))
        .bg(rgb(encore::CONTEXT_MENU_BG))
        .shadow_2xl()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
}

fn scroll_card(id: &'static str, height: f32, rows: Div) -> impl IntoElement {
    div().id(id).h(px(height)).overflow_y_scrollbar().p(px(PADDING)).child(rows)
}

fn separator() -> Div {
    div().my(px(4.)).h(px(1.)).flex_shrink_0().bg(rgba(0xFFFFFF1A))
}

fn action_row(id: String, icon: &'static str, color: u32, label: impl Into<SharedString>, cx: &mut Cx<'_>) -> Stateful<Div> {
    menu_row(SharedString::from(id.clone()), icon, color, label)
        .on_click(cx.listener(move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: id.clone() }, cx)))
}

fn flyout_action_row(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    action: FlyoutAction,
    row: &str,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let row = row.to_owned();
    menu_row(id, icon, TEXT_SECONDARY, label).on_click(cx.listener(move |app, _, _, cx| {
        for id in flyout_actions(action, &row) {
            app.dispatch(UiAction::Clicked { id }, cx);
        }
    }))
}

fn menu_row(id: impl Into<ElementId>, icon: &'static str, color: u32, label: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).w_full().h(px(ROW)).flex_shrink_0().px_3().rounded(px(encore::RADIUS_SM))
        .hover(|el| el.bg(rgba(encore::BACKGROUND_TINTED_BASE)).text_color(rgb(TEXT_PRIMARY)))
        .cursor_pointer().flex().items_center().gap_3().text_sm().text_color(rgba(0xFFFFFFE6))
        .child(div().flex_shrink_0().child(glyph(icon, 16., color)))
        .child(div().min_w_0().truncate().child(label.into()))
}
