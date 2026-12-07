//! The phone's "Change image" sheet, opened from a playlist's cover.

use super::*;
use surco_engine::backend::PictureFor;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let has_picture = match state.cover_menu {
        Some(PictureFor::Playlist(id)) => state
            .collection
            .playlist(id)
            .and_then(|list| list.picture.as_ref())
            .is_some(),
        Some(PictureFor::Profile) => state.profile.picture.is_some(),
        None => false,
    };
    let content = div()
        .flex()
        .flex_col()
        .px_4()
        .pb_4()
        .child(
            div()
                .py_3()
                .text_center()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .child(text("mobile-change-image")),
        )
        .child(cover_row(
            "cover-menu-library",
            "mobile-cover-library",
            TEXT_PRIMARY,
            cx,
        ))
        .child(cover_row(
            "cover-menu-camera",
            "mobile-cover-camera",
            TEXT_PRIMARY,
            cx,
        ))
        .when(has_picture, |column| {
            column.child(cover_row(
                "cover-menu-remove",
                "mobile-cover-remove",
                0xF15E6C,
                cx,
            ))
        })
        .child(cover_row(
            "cover-menu-close",
            "desktop-lib-cancel",
            TEXT_PRIMARY,
            cx,
        ));
    sheet::render(
        "cover-menu-sheet",
        content,
        Some("cover-menu-close"),
        SheetSize::Content,
        app.bridge.state.motion,
        window,
        cx,
    )
}

fn cover_row(id: &'static str, label: &str, color: u32, cx: &mut Cx<'_>) -> Stateful<Div> {
    div()
        .id(id)
        .min_h(px(52.))
        .flex()
        .items_center()
        .px_2()
        .rounded(px(6.))
        .text_size(px(16.))
        .text_color(rgb(color))
        .hover(|style| style.bg(rgba(0xFFFFFF1A)))
        .active(|style| style.bg(rgba(0xFFFFFF26)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
        .child(text(label))
}
