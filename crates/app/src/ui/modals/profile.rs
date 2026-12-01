//! The profile details dialog, Spotify's: the picture and the name, edited while
//! `profile_draft` is set.

use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        Placement, Sizable,
    },
    base::ElementExt,
    prelude::*,
    *,
};
use surco_engine::UiAction;

use crate::{host::SurcoApp, icons::glyph, ui::{menu, text}};

use super::{input, Cx, SheetSize};

const WHITE: u32 = 0xFFFFFF;
const ERROR: u32 = 0xF15E6C;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let draft = app.bridge.state.profile_draft.clone().unwrap_or_default();
    let picture_name = app.bridge.state.profile.picture.clone();
    let has_picture = picture_name.is_some();
    let picture = app.cover(picture_name.as_deref());
    let blank = draft.trim().is_empty();
    let mobile = crate::ui::mobile_layout();
    // On phones the picture is changed from the "Change image" sheet, not a file dialog.
    let photo_id: &'static str = if mobile { "profile-cover-menu" } else { "profile-picture" };

    let avatar = div()
        .relative()
        .size(px(180.))
        .flex_shrink_0()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(0x333333))
        .when(mobile, |d| d.on_prepaint(|bounds, _, _| super::remember_origin(bounds)))
        .group("profile-modal-avatar")
        .child(match picture {
            Some(image) => img(image).size_full().rounded_full().object_fit(ObjectFit::Cover).into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(glyph("profile", 72., 0xB3B3B3))
                .into_any_element(),
        })
        .child(
            div()
                .id("profile-modal-photo")
                .absolute()
                .inset_0()
                .rounded_full()
                .bg(rgba(0x00000080))
                .opacity(0.)
                .group_hover("profile-modal-avatar", |s| s.opacity(1.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: photo_id.into() }, cx);
                }))
                .child(glyph("pencil", 32., WHITE))
                .child(div().text_sm().text_color(rgb(WHITE)).child(text("desktop-choose-photo"))),
        )
        .child(
            div()
                .absolute()
                .top_2()
                .right_2()
                .child(photo_menu(has_picture, cx)),
        );
    let avatar = if mobile {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(avatar)
            .child(
                div()
                    .id("profile-change-photo")
                    .py_1()
                    .cursor_pointer()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(WHITE))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "profile-cover-menu".into() }, cx);
                    }))
                    .child(text("mobile-change-image")),
            )
            .into_any_element()
    } else {
        avatar.into_any_element()
    };

    let field = input(app, "profile-name", &draft, "desktop-profile-name-placeholder", window, cx).appearance(false);
    let name = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(px(11.)).text_color(rgb(0xB3B3B3)).child(text("desktop-profile-name")))
        .child(
            div()
                .h(px(40.))
                .px_3()
                .rounded(px(4.))
                .bg(rgba(0xFFFFFF1A))
                .flex()
                .items_center()
                .child(field.w_full()),
        )
        .when(blank, |d| {
            d.child(div().text_sm().text_color(rgb(ERROR)).child(text("desktop-profile-name-required")))
        });

    let save = div()
        .id("profile-save")
        .h(px(48.))
        .px_8()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(WHITE))
        .hover(|s| s.bg(rgb(0xF0F0F0)))
        .cursor_pointer()
        .text_size(px(16.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x000000))
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: "profile-save".into() }, cx);
        }))
        .child(text("desktop-save"));

    let grid = div()
        .flex()
        .gap_4()
        .child(avatar)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_4()
                .child(name)
                .child(div().flex().justify_end().child(save)),
        );

    let close = div()
        .id("profile-close")
        .size(px(32.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .mt(px(-8.))
        .mr(px(-8.))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xFFFFFF1A)))
        .active(|s| s.bg(rgba(0xFFFFFF33)))
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: "profile-cancel".into() }, cx);
        }))
        .child(glyph("close", 16., WHITE).opacity(0.7));

    let header = div()
        .flex()
        .items_start()
        .justify_between()
        .p_6()
        .child(div().text_size(px(24.)).font_weight(FontWeight::BOLD).child(text("desktop-profile-details")))
        .child(close);

    let body = div()
        .px_6()
        .pb_6()
        .flex()
        .flex_col()
        .gap_4()
        .child(grid)
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .child(text("desktop-profile-details-detail")),
        );

    if crate::ui::mobile_layout() {
        let content = div().id("profile-sheet-body").min_h_0().overflow_y_scroll()
            .flex().flex_col().child(header).child(body);
    return super::sheet::render("profile-sheet", content, Some("profile-cancel"), SheetSize::Content,
            app.bridge.state.motion, window, cx);
    }

    let dialog = div()
        .id("profile-details")
        .w(px(524.))
        .max_w_full()
        .rounded(px(8.))
        .bg(rgb(0x282828))
        .text_color(rgb(WHITE))
        .shadow(vec![BoxShadow {
            color: rgba(0x0000004D).into(),
            offset: point(px(0.), px(4.)),
            blur_radius: px(4.),
            spread_radius: px(0.),
            inset: false,
        }])
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .flex()
        .flex_col()
        .child(header)
        .child(body);

    div().absolute().inset_0().child(
        div()
            .id("profile-backdrop")
            .size_full()
            .occlude()
            .bg(rgba(0x12121229))
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: "profile-cancel".into() }, cx);
                }),
            )
            .child(dialog),
    )
}

/// The round "..." over the picture: choose a photo, or remove the one there is.
fn photo_menu(has_picture: bool, cx: &Cx<'_>) -> impl IntoElement {
    let button = Button::new("profile-photo-options")
        .ghost()
        .small()
        .rounded_full()
        .size(px(32.))
        .p_0()
        .bg(rgba(0x000000B3))
        .child(glyph("more", 20., WHITE))
        .accessibility_label(text("common-options"));
    let mobile = crate::ui::mobile_layout();
    let mut items = vec![menu::Item::new(text("desktop-choose-photo"), move |app, cx| {
        app.dispatch(UiAction::Clicked { id: if mobile { "profile-cover-menu" } else { "profile-picture" }.into() }, cx);
    })
    .icon("surco/picture.svg")];
    // On phones removing the picture lives in the "Change image" sheet.
    if has_picture && !mobile {
        items.push(menu::Item::new(text("desktop-remove-photo"), |app, cx| {
            app.dispatch(UiAction::Clicked { id: "profile-picture-remove".into() }, cx);
        })
        .icon("icons/trash.svg"));
    }
    menu::dropdown("profile-photo-options", button, 224., items, Some((text("common-options"), Placement::Top)), cx)
}
