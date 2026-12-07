use surco_engine::handoff::{Bundle, Parts};

use super::*;
use crate::ui::skeleton::shimmer_box;

/// The parts in list order: the toggle id, its name and its detail.
const PARTS: [(&str, &str, &str); 7] = [
    (
        "handoff-part:profile",
        "desktop-handoff-profile",
        "desktop-handoff-profile-detail",
    ),
    (
        "handoff-part:playlists",
        "desktop-playlists",
        "desktop-handoff-playlists-detail",
    ),
    (
        "handoff-part:liked",
        "common-liked-songs",
        "desktop-handoff-liked-detail",
    ),
    (
        "handoff-part:library",
        "desktop-handoff-library",
        "desktop-handoff-library-detail",
    ),
    (
        "handoff-part:history",
        "desktop-handoff-history",
        "desktop-handoff-history-detail",
    ),
    (
        "handoff-part:settings",
        "common-settings",
        "desktop-handoff-settings-detail",
    ),
    (
        "handoff-part:equalizer",
        "common-equalizer",
        "desktop-handoff-equalizer-detail",
    ),
];

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else {
        return column();
    };
    let phone = crate::ui::mobile_layout();
    let receiving = handoff.receiving;
    let header = if phone {
        phone_title(text("desktop-handoff")).into_any_element()
    } else {
        div()
            .flex()
            .justify_between()
            .items_start()
            .gap_4()
            .child(
                div()
                    .text_size(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .child(text("desktop-handoff")),
            )
            .child(close_button(cx))
            .into_any_element()
    };
    let view = column()
        .child(header)
        .child(detail(text("desktop-handoff-detail")))
        .child(tabs(receiving, cx));
    let body = if receiving {
        receive(app, window, cx, phone)
    } else {
        send(app, window, phone, cx)
    };
    // The desktop card puts 20px between the tabs and the body.
    view.child(div().when(!phone, |wrap| wrap.mt_2()).child(body))
}

fn send(app: &mut SurcoApp, window: &mut Window, phone: bool, cx: &mut Cx<'_>) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else {
        return column();
    };
    let (offer, parts) = (handoff.offer.clone(), handoff.parts);
    let (push_code, pushing, pushed) = (
        handoff.push_code.clone(),
        handoff.pushing,
        handoff.pushed.clone(),
    );
    let reduce_motion = app.bridge.state.settings.reduce_motion;
    let motion = app.bridge.state.motion;
    let ready = matches!(offer, Some(Ok(_)));
    let offer = offer.map(|result| {
        result.map(|(offer, qr)| (offer.code, qr.map(|raster| app.image_for(&raster))))
    });
    let mut view = column();
    match offer {
        Some(Ok((code, image))) if phone => {
            view = view.child(code_card(&code, cx));
            if let Some(image) = image {
                view = view.child(
                    column().items_center().child(
                        div().p_3().rounded(px(16.)).bg(rgb(0xFFFFFF)).child(
                            img(image)
                                .size(px(220.))
                                .rounded(px(4.))
                                .object_fit(ObjectFit::Contain),
                        ),
                    ),
                );
            }
            view = view.child(detail(text("desktop-handoff-scan-detail")).text_center());
        }
        Some(Ok((code, image))) => {
            let code_row = row()
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(28.))
                        .font_weight(FontWeight::BOLD)
                        .whitespace_nowrap()
                        .child(code),
                )
                .child(pill(
                    "handoff-copy",
                    copy_label(),
                    Tone::Outline,
                    32.,
                    true,
                    cx,
                ));
            let mut columns = div().flex().items_start().gap(px(24.));
            if let Some(image) = image {
                columns = columns.child(
                    div().p_3().rounded(px(8.)).bg(rgb(0xFFFFFF)).child(
                        img(image)
                            .size(px(156.))
                            .rounded(px(4.))
                            .object_fit(ObjectFit::Contain),
                    ),
                );
            }
            view = view.child(columns.child(offer_text(code_row)));
        }
        Some(Err(error)) => {
            let retry = pill(
                "handoff-tab:send",
                text("common-retry"),
                Tone::Outline,
                if phone { 48. } else { 32. },
                true,
                cx,
            );
            view = view
                .child(failure(error))
                .child(retry.when(phone, |retry| retry.w_full()));
        }
        None if phone => {
            view = view
                .child(
                    div()
                        .w_full()
                        .h(px(88.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(shimmer_box(
                            "handoff-code-shimmer",
                            px(142.).into(),
                            px(32.),
                            4.,
                            motion,
                        )),
                )
                .child(
                    shimmer_box("handoff-qr-shimmer", px(244.).into(), px(244.), 16., motion)
                        .mx_auto(),
                )
                .child(detail(text("desktop-handoff-starting")).text_center());
        }
        None => {
            let code = shimmer_box("handoff-code-shimmer", px(200.).into(), px(28.), 4., motion);
            let qr = shimmer_box("handoff-qr-shimmer", px(180.).into(), px(180.), 8., motion);
            view = view.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(24.))
                    .child(qr)
                    .child(offer_text(code)),
            );
        }
    }
    if !phone {
        view = view.child(push_section(app, push_code, pushing, pushed, window, cx));
    }
    view.child(heading(text("desktop-handoff-what")))
        .child(part_rows(parts, None, reduce_motion, window, cx))
        .when(ready, |view| view.child(waiting()))
}

/// Desktop send: type the code a phone or television shows in its inbox, and send this account to it.
fn push_section(
    app: &mut SurcoApp,
    code: String,
    pushing: bool,
    pushed: Option<Result<(), String>>,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let disabled = pushing || code.trim().is_empty();
    let label = text(if pushing {
        "desktop-handoff-pushing"
    } else {
        "desktop-handoff-send"
    });
    let field = code_box().flex_1().child(
        input(
            app,
            "handoff-push-code",
            &code,
            "desktop-handoff-receive-code",
            window,
            cx,
        )
        .appearance(false),
    );
    let send = pill("handoff-push", label, Tone::Accent, 40., !disabled, cx);
    let status = match pushed {
        Some(Ok(())) => row()
            .gap(px(8.))
            .child(glyph("check", 16., ACCENT))
            .child(detail(text("desktop-handoff-pushed"))),
        Some(Err(error)) => failure(error),
        None => column(),
    };
    column()
        .gap(px(12.))
        .child(heading(text("desktop-handoff-push-title")))
        .child(detail(text("desktop-handoff-push-detail")))
        .child(row().gap(px(12.)).items_center().child(field).child(send))
        .child(status)
}

pub(super) fn receive(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Cx<'_>,
    phone: bool,
) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else {
        return column();
    };
    let address = handoff.address.clone();
    let (fetching, typing, parts) = (handoff.fetching, handoff.typing, handoff.parts);
    let offer = handoff.offer.as_ref().map(|result| {
        result
            .as_ref()
            .map(|(offer, _)| offer.code.clone())
            .map_err(|error| error.clone())
    });
    let reduce_motion = app.bridge.state.settings.reduce_motion;
    let motion = app.bridge.state.motion;
    let height = if phone { 48. } else { 40. };
    // Built before the field borrows the app mutably.
    let results = match &handoff.fetched {
        Some(Ok(bundle)) => column()
            .child(heading(text("desktop-handoff-came")))
            .child(part_rows(parts, Some(bundle), reduce_motion, window, cx))
            .child(detail(text("desktop-handoff-replace-detail")))
            .child(
                pill(
                    "handoff-take",
                    text("desktop-handoff-take"),
                    Tone::Accent,
                    height,
                    true,
                    cx,
                )
                .w_full(),
            ),
        Some(Err(error)) => column().child(failure(error.clone())),
        None => column(),
    };
    if phone && matches!(handoff.fetched, Some(Ok(_))) {
        return results;
    }
    if !phone {
        let field = code_box().w_full().child(
            input(
                app,
                "handoff-address",
                &address,
                "desktop-handoff-receive-code",
                window,
                cx,
            )
            .appearance(false),
        );
        return column()
            .child(detail(text("desktop-handoff-receive-detail")))
            .child(field)
            .child(fetch_button(fetching, &address, Tone::Accent, height, cx))
            .child(results);
    }
    if typing {
        let field = code_box().w_full().child(
            input(
                app,
                "handoff-address",
                &address,
                "desktop-handoff-receive-code",
                window,
                cx,
            )
            .appearance(false),
        );
        return column()
            .gap(px(12.))
            .child(type_header(cx))
            .child(detail(text("common-handoff-type-detail")))
            .child(field)
            .child(fetch_button(fetching, &address, Tone::Light, height, cx))
            .child(results);
    }
    inbox(offer, motion, cx).child(results)
}

/// The desktop receive's and the phone's type view's search pill.
fn fetch_button(
    fetching: bool,
    address: &str,
    tone: Tone,
    height: f32,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let disabled = fetching || address.trim().is_empty();
    let label = text(if fetching {
        "desktop-handoff-fetching"
    } else {
        "desktop-handoff-look"
    });
    pill("handoff-fetch", label, tone, height, !disabled, cx).w_full()
}

/// The field's frame: translucent, so it stands out on the desktop card and on the phone's sheet alike.
fn code_box() -> Div {
    div()
        .h(px(56.))
        .px_4()
        .rounded(px(8.))
        .text_size(px(18.))
        .flex()
        .items_center()
        .bg(rgba(0xFFFFFF12))
        .border_1()
        .border_color(rgba(0xFFFFFF1F))
}

/// The phone's inbox: its own code for a computer to type, and the two ways to read another device's.
fn inbox(offer: Option<Result<String, String>>, motion: bool, cx: &mut Cx<'_>) -> Div {
    let ready = matches!(&offer, Some(Ok(_)));
    let code = match offer {
        Some(Ok(code)) => div()
            .text_size(px(32.))
            .font_weight(FontWeight::BOLD)
            .whitespace_nowrap()
            .child(code)
            .into_any_element(),
        Some(Err(error)) => column()
            .items_center()
            .gap_3()
            .child(failure(error))
            .child(
                pill(
                    "handoff-tab:receive",
                    text("common-retry"),
                    Tone::Outline,
                    48.,
                    true,
                    cx,
                )
                .w_full(),
            )
            .into_any_element(),
        None => shimmer_box("handoff-code-shimmer", px(142.).into(), px(32.), 4., motion)
            .into_any_element(),
    };
    let card = column()
        .items_center()
        .text_center()
        .gap_3()
        .p_5()
        .w_full()
        .rounded(px(12.))
        .bg(rgb(0x1F1F1F))
        .child(
            div()
                .text_size(px(14.))
                .text_color(rgb(TEXT_SECONDARY))
                .child(text("common-handoff-your-code")),
        )
        .child(code)
        .child(detail(text("common-handoff-inbox-detail")))
        .when(ready, |d| d.child(waiting()));
    column()
        .gap_3()
        .child(card)
        .child(divider())
        .child(
            pill(
                "handoff-scan",
                row()
                    .gap(px(8.))
                    .child(glyph("qr-code", 18., TEXT_PRIMARY))
                    .child(text("common-handoff-scan-qr")),
                Tone::Outline,
                48.,
                true,
                cx,
            )
            .w_full(),
        )
        .child(
            pill(
                "handoff-type",
                text("common-handoff-type-code"),
                Tone::Outline,
                48.,
                true,
                cx,
            )
            .w_full(),
        )
}

/// The type view's header: a round back button and the title.
fn type_header(cx: &mut Cx<'_>) -> Div {
    let press = cx.listener(|app, _, _, cx| {
        app.dispatch(
            UiAction::Clicked {
                id: "handoff-type-back".to_owned(),
            },
            cx,
        );
    });
    row()
        .items_center()
        .gap_3()
        .child(
            div()
                .id("handoff-type-back")
                .size(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(|style| style.bg(rgba(0xFFFFFF1A)))
                .on_click(press)
                .child(glyph("chevron-left", 20., TEXT_PRIMARY)),
        )
        .child(
            div()
                .text_size(px(18.))
                .font_weight(FontWeight::BOLD)
                .child(text("common-handoff-type-title")),
        )
}

/// The parts as Spotify settings rows; a bundle hides the parts it does not hold.
fn part_rows(
    mut parts: Parts,
    bundle: Option<&Bundle>,
    reduce_motion: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let available = bundle.map(|b| {
        [
            b.profile.is_some(),
            !b.playlists.is_empty(),
            !b.liked.is_empty(),
            !b.kept.is_empty(),
            !b.heard.is_empty(),
            b.settings.is_some(),
            b.equalizer.is_some(),
        ]
    });
    let mut view = column();
    for (index, (id, label, explanation)) in PARTS.into_iter().enumerate() {
        if available.is_some_and(|present| !present[index]) {
            continue;
        }
        let selected = parts
            .by_name(id.trim_start_matches("handoff-part:"))
            .is_some_and(|value| *value);
        view = view.child(
            settings::toggle_row(id, label, explanation, selected, reduce_motion, window, cx)
                .element,
        );
    }
    view
}

/// Spotify's filter chip: a selected chip turns white, and a part shows a check when chosen.
fn chip(
    id: String,
    label: impl Into<SharedString>,
    selected: bool,
    check: bool,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let action = id.clone();
    let press = cx.listener(move |app, _, _, cx| {
        app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
    });
    let view = div()
        .id(id)
        .h(px(32.))
        .px_3()
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded_full()
        .text_size(px(14.))
        .cursor_pointer()
        .on_click(press);
    let view = if selected {
        view.bg(rgb(TEXT_PRIMARY))
            .text_color(rgb(0x000000))
            .font_weight(FontWeight::BOLD)
    } else {
        view.bg(rgba(0xFFFFFF12))
            .text_color(rgb(TEXT_PRIMARY))
            .font_weight(FontWeight::MEDIUM)
            .hover(|style| style.bg(rgba(0xFFFFFF1F)))
    };
    view.when(selected && check, |view| {
        view.child(glyph("check", 12., 0x000000))
    })
    .child(label.into())
}

fn tabs(receiving: bool, cx: &mut Cx<'_>) -> Div {
    row()
        .child(chip(
            "handoff-tab:send".into(),
            text("desktop-handoff-send"),
            !receiving,
            false,
            cx,
        ))
        .child(chip(
            "handoff-tab:receive".into(),
            text("desktop-handoff-receive"),
            receiving,
            false,
            cx,
        ))
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Accent,
    Light,
    Outline,
}

/// A full pill: green for the main action, white for the phone's search, outline for secondary.
fn pill(
    id: &'static str,
    label: impl IntoElement,
    tone: Tone,
    height: f32,
    enabled: bool,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let press = cx.listener(move |app, _, _, cx| {
        app.dispatch(UiAction::Clicked { id: id.to_string() }, cx);
    });
    let view = div()
        .id(id)
        .h(px(height))
        .px_6()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .font_weight(FontWeight::BOLD)
        .text_size(px(if height >= 48. { 16. } else { 14. }))
        .when(enabled, |view| view.cursor_pointer().on_click(press));
    let view = match (tone, enabled) {
        (Tone::Outline, _) => view
            .border_1()
            .border_color(rgba(0xFFFFFF47))
            .text_color(rgb(TEXT_PRIMARY))
            .hover(|style| style.border_color(rgb(TEXT_PRIMARY))),
        (_, false) => view.bg(rgba(0xFFFFFF1A)).text_color(rgba(0xFFFFFF4D)),
        (Tone::Accent, true) => view
            .bg(rgb(ACCENT))
            .text_color(rgb(0x000000))
            .hover(|style| style.bg(rgb(ACCENT_HOVER))),
        (Tone::Light, true) => view.bg(rgb(TEXT_PRIMARY)).text_color(rgb(0x000000)),
    };
    view.child(label)
}

fn copy_label() -> Div {
    row()
        .gap(px(8.))
        .child(glyph("copy-pair", 16., TEXT_PRIMARY))
        .child(text("desktop-handoff-copy-short"))
}

fn close_button(cx: &mut Cx<'_>) -> Stateful<Div> {
    let press = cx.listener(|app, _, _, cx| {
        app.dispatch(
            UiAction::Clicked {
                id: "handoff-close".to_owned(),
            },
            cx,
        );
    });
    div()
        .id("handoff-close")
        .group("handoff-close")
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(|style| style.bg(rgba(0xFFFFFF1A)))
        .on_click(press)
        .child(
            glyph("close", 16., TEXT_SECONDARY)
                .group_hover("handoff-close", |style| style.text_color(rgb(TEXT_PRIMARY))),
        )
}

/// The code under the phone's QR, large and spaced out, with the copy pill underneath.
fn code_card(code: &str, cx: &mut Cx<'_>) -> Div {
    // One line on the narrowest phone: a code reads as one thing, never split across lines.
    column()
        .items_center()
        .gap_3()
        .p_4()
        .w_full()
        .rounded(px(12.))
        .bg(rgb(0x2A2A2A))
        .child(
            div()
                .text_size(px(28.))
                .font_weight(FontWeight::BOLD)
                .whitespace_nowrap()
                .child(code.to_owned()),
        )
        .child(pill(
            "handoff-copy",
            copy_label(),
            Tone::Outline,
            40.,
            true,
            cx,
        ))
}

/// The desktop send card's right column: the phone and computer steps around the code.
fn offer_text(code: impl IntoElement) -> Div {
    column()
        .flex_1()
        .gap_2()
        .child(heading(text("desktop-handoff-with-phone")))
        .child(detail(text("desktop-handoff-scan-detail")))
        .child(divider())
        .child(detail(text("desktop-handoff-with-computer")))
        .child(code)
}

fn divider() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(div().h(px(1.)).flex_1().bg(rgba(0xFFFFFF1A)))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(TEXT_SECONDARY))
                .child(text("common-or")),
        )
        .child(div().h(px(1.)).flex_1().bg(rgba(0xFFFFFF1A)))
}

fn waiting() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().size(px(8.)).rounded_full().bg(rgb(ACCENT)))
        .child(detail(text("desktop-handoff-waiting")))
}

fn heading(label: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(16.))
        .font_weight(FontWeight::BOLD)
        .child(label.into())
}

fn phone_title(label: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(22.))
        .font_weight(FontWeight::BOLD)
        .child(label.into())
}

fn failure(label: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .text_color(rgb(0xF15E6C))
        .child(label.into())
}
