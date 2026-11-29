//! Track-specific option rendering.

use super::*;

pub(super) fn render_track_menu_popover(app: &mut SurcoApp, window: &Window, cx: &mut Cx<'_>) -> Div {
    let vp = window.viewport_size();
    let vp_w = f32::from(vp.width);
    let vp_h = f32::from(vp.height);
    let menu_w = 256.0_f32;
    let menu_h = 360.0_f32;
    let (left, top) = if let Some(anchor) = app.menu_anchor {
        let x = (f32::from(anchor.x) - menu_w + 16.0).clamp(12.0, (vp_w - menu_w - 12.0).max(12.0));
        let y = (f32::from(anchor.y) + 8.0).clamp(12.0, (vp_h - menu_h - 84.0).max(12.0));
        (x, y)
    } else {
        ((vp_w - menu_w) * 0.5, (vp_h - menu_h) * 0.4)
    };

    let card = div()
        .id("track-menu-popover")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(menu_w))
        .max_h(px(420.))
        .rounded(px(encore::RADIUS_BASE))
        .bg(rgb(encore::CONTEXT_MENU_BG))
        .shadow_2xl()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id("track-menu-scroll")
                .max_h(px(416.))
                .overflow_y_scrollbar()
                .p(px(4.))
                .child(track_context_menu(app, cx)),
        )
        .with_animation(
            "anim:track-menu",
            Animation::new(Duration::from_millis(120)).with_easing(ease_in_out),
            |el, delta| el.opacity(delta),
        );

    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("track-menu-backdrop")
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "menu-close".into() }, cx);
                    }),
                )
                .child(card),
        )
}

fn icon_menu_item(
    id: String,
    icon_name: &'static str,
    icon_color: u32,
    label: impl Into<SharedString>,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let action = id.clone();
    div()
        .id(SharedString::from(id))
        .w_full()
        .h(px(40.))
        .px_3()
        .rounded(px(encore::RADIUS_SM))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)).text_color(rgb(TEXT_PRIMARY)))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_3()
        .text_sm()
        .text_color(rgba(0xFFFFFFE6))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(glyph(icon_name, 16., icon_color))
        .child(label.into())
}

fn track_context_menu(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let Some(row_id) = app.bridge.state.menu.clone() else {
        return div();
    };
    let track = app.bridge.state.track_at(&row_id).cloned();
    let liked = track.as_ref().is_some_and(|t| app.bridge.state.is_liked(&t.id));
    let saved = track.as_ref().is_some_and(|t| app.bridge.state.is_saved(&t.id));
    let has_album = track.as_ref().is_some_and(|t| t.album_id.is_some());
    let in_playlist = matches!(app.bridge.state.page, Page::Playlist(_));
    let playlists: Vec<(u64, String)> = app
        .bridge
        .state
        .collection
        .playlists
        .iter()
        .map(|p| (p.id, p.name.clone()))
        .collect();

    let sep = || div().my(px(4.)).h(px(1.)).bg(rgba(0xFFFFFF1A));

    let mut menu = column()
        .gap_0()
        .child(icon_menu_item(
            format!("do:add-new:{row_id}"),
            "plus",
            TEXT_SECONDARY,
            text("desktop-add-to-new-playlist"),
            cx,
        ))
        .child(icon_menu_item(
            format!("do:like:{row_id}"),
            if liked { "added-circle" } else { "heart-fill" },
            if liked { ACCENT } else { 0x9B8CFF },
            if liked { text("desktop-remove-like") } else { text("common-like") },
            cx,
        ))
        .child(icon_menu_item(
            format!("do:queue:{row_id}"),
            "queue",
            TEXT_SECONDARY,
            text("desktop-add-to-queue"),
            cx,
        ))
        .child(icon_menu_item(
            format!("do:next:{row_id}"),
            "next",
            TEXT_SECONDARY,
            text("desktop-play-next"),
            cx,
        ))
        .child(sep())
        .child(icon_menu_item(
            if saved { format!("do:unsave:{row_id}") } else { format!("do:save:{row_id}") },
            if saved { "downloaded" } else { "download-circle" },
            if saved { ACCENT } else { TEXT_SECONDARY },
            if saved { text("desktop-remove-download") } else { text("desktop-download-offline") },
            cx,
        ))
        .child(icon_menu_item(
            format!("do:artist:{row_id}"),
            "profile",
            TEXT_SECONDARY,
            text("desktop-go-to-artist"),
            cx,
        ))
        .when(has_album, |d| {
            d.child(icon_menu_item(
                format!("do:album:{row_id}"),
                "music",
                TEXT_SECONDARY,
                text("desktop-go-to-album"),
                cx,
            ))
        })
        .child(sep())
        .child(icon_menu_item(
            format!("do:share:{row_id}"),
            "share-2",
            TEXT_SECONDARY,
            text("common-share-song"),
            cx,
        ));

    if !playlists.is_empty() {
        menu = menu.child(sep());
        for (pl_id, pl_name) in playlists.into_iter().take(5) {
            menu = menu.child(icon_menu_item(
                format!("do:add-{pl_id}:{row_id}"),
                "plus",
                TEXT_SECONDARY,
                format!("{} · {pl_name}", text("desktop-add-to")),
                cx,
            ));
        }
    }
    if in_playlist {
        menu = menu.child(sep()).child(icon_menu_item(
            format!("do:remove:{row_id}"),
            "close",
            TEXT_SECONDARY,
            text("desktop-remove-from-playlist"),
            cx,
        ));
    }
    menu
}
