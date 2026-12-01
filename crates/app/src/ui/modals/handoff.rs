use surco_engine::handoff::{Bundle, Parts};

use super::*;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else { return column() };
    let phone = crate::ui::mobile_layout();
    let receiving = handoff.receiving;
    let mut view = column()
        .child(if phone { phone_title(text("desktop-handoff")) } else { title(text("desktop-handoff")) })
        .child(hint(phone, text("desktop-handoff-detail")))
        .child(if phone {
            segmented_tabs(receiving, cx)
        } else {
            row().child(button("handoff-tab:send", text("desktop-handoff-send"), cx).selected(!receiving))
                .child(button("handoff-tab:receive", text("desktop-handoff-receive"), cx).selected(receiving))
        });
    if receiving {
        view = view.child(receive(app, window, cx, phone));
    } else {
        let parts = handoff.parts;
        match &handoff.offer {
            Some(Ok((offer, qr))) => {
                let code = offer.code.clone();
                let qr = qr.clone();
                if phone {
                    view = view.child(code_card(&code, cx));
                } else {
                    view = view.child(detail(text("desktop-handoff-computer-detail")))
                        .child(row().child(title(code)).child(button("handoff-copy", text("desktop-handoff-copy"), cx)));
                }
                if let Some(qr) = qr {
                    view = if phone {
                        view.child(column().items_center().child(div().p_3().rounded(px(16.)).bg(rgb(0xFFFFFF))
                            .child(img(app.image_for(&qr)).size(px(220.)).object_fit(ObjectFit::Contain))))
                            .child(phone_detail(text("desktop-handoff-phone-detail")).text_center())
                    } else {
                        view.child(img(app.image_for(&qr)).size(px(150.)).object_fit(ObjectFit::Contain))
                            .child(detail(text("desktop-handoff-phone-detail")))
                    };
                }
            }
            Some(Err(error)) => {
                view = view.child(failure(phone, error.clone()))
                    .child(if phone {
                        pill("handoff-tab:send", text("common-retry"), Tone::Outline, true, cx).w_full().into_any_element()
                    } else {
                        button("handoff-tab:send", text("common-retry"), cx).into_any_element()
                    });
            }
            None => view = view.child(hint(phone, text("desktop-handoff-starting"))),
        }
        view = view.child(section(text("desktop-handoff-what")).child(part_buttons(parts, None, cx)));
    }
    view.child(actions().child(button("handoff-close", text("common-close"), cx)))
}

pub(super) fn receive(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>, phone: bool) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else { return column() };
    let address = handoff.address.clone();
    let fetching = handoff.fetching;
    let mut view = column().child(hint(phone, text("desktop-handoff-receive-detail")));
    match &handoff.fetched {
        Some(Ok(bundle)) => {
            let take = if phone {
                pill("handoff-take", text("desktop-handoff-take"), Tone::Accent, true, cx).w_full().into_any_element()
            } else {
                primary_button("handoff-take", text("desktop-handoff-take"), cx).into_any_element()
            };
            view = view.child(section(text("desktop-handoff-came"))
                .child(part_buttons(handoff.parts, Some(bundle), cx))
                .child(hint(phone, text("desktop-handoff-replace-detail")))
                .child(take));
        }
        Some(Err(error)) => view = view.child(failure(phone, error.clone())),
        None => {}
    }
    let field = input(app, "handoff-address", &address, "desktop-handoff-receive-code", window, cx).appearance(!phone);
    let field = if phone {
        div().h(px(48.)).w_full().px_3().rounded(px(8.)).bg(rgb(0x2A2A2A)).flex().items_center().child(field).into_any_element()
    } else {
        field.into_any_element()
    };
    let label = text(if fetching { "desktop-handoff-fetching" } else { "desktop-handoff-look" });
    let disabled = fetching || address.trim().is_empty();
    let fetch = if phone {
        pill("handoff-fetch", label, Tone::Accent, !disabled, cx).w_full().into_any_element()
    } else {
        button("handoff-fetch", label, cx).disabled(disabled).into_any_element()
    };
    let mut out = view;
    if cfg!(any(target_os = "android", target_os = "ios")) {
        out = out
            .child(pill("handoff-scan", text("common-scan-code"), Tone::Accent, true, cx).w_full())
            .child(hint(phone, text("desktop-handoff-or-type")));
    }
    out.child(field).child(fetch)
}

fn part_buttons(mut parts: Parts, bundle: Option<&Bundle>, cx: &mut Cx<'_>) -> Div {
    let available = bundle.map(|b| [b.profile.is_some(), !b.playlists.is_empty(), !b.liked.is_empty(),
        !b.kept.is_empty(), !b.heard.is_empty(), b.settings.is_some(), b.equalizer.is_some()]);
    let entries = [
        ("profile", "desktop-handoff-profile"), ("playlists", "desktop-playlists"),
        ("liked", "common-liked-songs"), ("library", "desktop-handoff-library"),
        ("history", "desktop-handoff-history"), ("settings", "common-settings"), ("equalizer", "common-equalizer"),
    ];
    row().children(entries.into_iter().enumerate().filter(|(index, _)| available.is_none_or(|present| present[*index]))
        .map(|(_, (id, label))| button(format!("handoff-part:{id}"), text(label), cx)
            .selected(parts.by_name(id).is_some_and(|value| *value))))
}

// Phone-only pieces: a segmented control, pills, and restyled text. Desktop keeps the helpers above.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Accent,
    Outline,
    Light,
    Segment(bool),
}

fn phone_title(label: impl Into<SharedString>) -> Div {
    div().text_size(px(22.)).font_weight(FontWeight::BOLD).child(label.into())
}

fn phone_detail(label: impl Into<SharedString>) -> Div {
    div().text_size(px(14.)).text_color(rgb(TEXT_SECONDARY)).child(label.into())
}

fn hint(phone: bool, label: impl Into<SharedString>) -> Div {
    if phone { phone_detail(label) } else { detail(label) }
}

fn failure(phone: bool, label: impl Into<SharedString>) -> Div {
    if phone {
        div().text_size(px(14.)).text_color(rgb(0xF15E6C)).child(label.into())
    } else {
        detail(label)
    }
}

fn segmented_tabs(receiving: bool, cx: &mut Cx<'_>) -> Div {
    div().flex().w_full().p_1().rounded_full().bg(rgb(0x2A2A2A))
        .child(pill("handoff-tab:send", text("desktop-handoff-send"), Tone::Segment(!receiving), true, cx)
            .flex_1().h(px(36.)).text_size(px(14.)))
        .child(pill("handoff-tab:receive", text("desktop-handoff-receive"), Tone::Segment(receiving), true, cx)
            .flex_1().h(px(36.)).text_size(px(14.)))
}

/// Shows the offer code large and spaced out, with the copy pill underneath.
fn code_card(code: &str, cx: &mut Cx<'_>) -> Div {
    // One line on the narrowest phone: a code reads as one thing, never split across lines.
    column().items_center().gap_3().p_4().w_full().rounded(px(12.)).bg(rgb(0x2A2A2A))
        .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).whitespace_nowrap().child(code.to_owned()))
        .child(pill("handoff-copy", text("desktop-handoff-copy"), Tone::Light, true, cx).h(px(36.)))
}

fn pill(id: &'static str, label: impl Into<SharedString>, tone: Tone, enabled: bool, cx: &mut Cx<'_>) -> Stateful<Div> {
    let (fill, ink) = match tone {
        Tone::Accent => (Some(ACCENT), 0x000000),
        Tone::Outline => (None, TEXT_PRIMARY),
        Tone::Light | Tone::Segment(true) => (Some(TEXT_PRIMARY), BG_SURFACE),
        Tone::Segment(false) => (None, TEXT_PRIMARY),
    };
    let segment = matches!(tone, Tone::Segment(_));
    let press = cx.listener(move |app, _, _, cx| {
        app.dispatch(UiAction::Clicked { id: id.to_string() }, cx);
    });
    let mut view = div().id(id).h(px(48.)).px_5().flex().items_center().justify_center().rounded_full()
        .text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(rgb(ink))
        .when(segment, |view| view.text_size(px(14.)))
        .when(tone == Tone::Outline, |view| view.border_1().border_color(rgba(0xFFFFFF47)))
        .when(enabled, |view| view.cursor_pointer().on_click(press))
        .when(!enabled, |view| view.opacity(0.5));
    if let Some(fill) = fill {
        view = view.bg(rgb(fill));
    }
    view.child(label.into())
}
