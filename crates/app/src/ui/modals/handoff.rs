use surco_engine::handoff::{Bundle, Parts};

use super::*;
use crate::ui::skeleton::shimmer_box;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else { return column() };
    let phone = crate::ui::mobile_layout();
    let receiving = handoff.receiving;
    let header = if phone {
        phone_title(text("desktop-handoff")).into_any_element()
    } else {
        div().flex().justify_between().items_start().gap_4()
            .child(div().text_size(px(24.)).font_weight(FontWeight::BOLD).child(text("desktop-handoff")))
            .child(close_button(cx))
            .into_any_element()
    };
    let view = column()
        .child(header)
        .child(detail(text("desktop-handoff-detail")))
        .child(tabs(receiving, cx));
    let body = if receiving { receive(app, window, cx, phone) } else { send(app, phone, cx) };
    // The desktop card puts 20px between the tabs and the body.
    view.child(div().when(!phone, |wrap| wrap.mt_2()).child(body))
}

fn send(app: &mut SurcoApp, phone: bool, cx: &mut Cx<'_>) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else { return column() };
    let (offer, parts) = (handoff.offer.clone(), handoff.parts);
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
                view = view.child(column().items_center().child(div().p_3().rounded(px(16.)).bg(rgb(0xFFFFFF))
                    .child(img(image).size(px(220.)).rounded(px(4.)).object_fit(ObjectFit::Contain))));
            }
            view = view.child(detail(text("desktop-handoff-scan-detail")).text_center());
        }
        Some(Ok((code, image))) => {
            let code_row = row().gap(px(12.))
                .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).whitespace_nowrap().child(code))
                .child(pill("handoff-copy", copy_label(), Tone::Outline, 32., true, cx));
            let mut columns = div().flex().items_start().gap(px(24.));
            if let Some(image) = image {
                columns = columns.child(div().p_3().rounded(px(8.)).bg(rgb(0xFFFFFF))
                    .child(img(image).size(px(156.)).rounded(px(4.)).object_fit(ObjectFit::Contain)));
            }
            view = view.child(columns.child(offer_text(code_row)));
        }
        Some(Err(error)) => {
            let retry = pill("handoff-tab:send", text("common-retry"), Tone::Outline, if phone { 48. } else { 32. }, true, cx);
            view = view.child(failure(error)).child(retry.when(phone, |retry| retry.w_full()));
        }
        None if phone => view = view.child(detail(text("desktop-handoff-starting"))),
        None => {
            let code = shimmer_box("handoff-code-shimmer", px(200.).into(), px(28.), 4., motion);
            let qr = shimmer_box("handoff-qr-shimmer", px(180.).into(), px(180.), 8., motion);
            view = view.child(div().flex().items_start().gap(px(24.)).child(qr).child(offer_text(code)));
        }
    }
    view.child(heading(text("desktop-handoff-what")))
        .child(part_chips(parts, None, cx))
        .when(ready, |view| view.child(waiting()))
}

pub(super) fn receive(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>, phone: bool) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else { return column() };
    let address = handoff.address.clone();
    let fetching = handoff.fetching;
    let height = if phone { 48. } else { 40. };
    let mut view = column();
    if phone {
        view = view.child(scan_card(cx)).child(divider());
    } else {
        view = view.child(detail(text("desktop-handoff-receive-detail")));
    }
    let disabled = fetching || address.trim().is_empty();
    let label = text(if fetching { "desktop-handoff-fetching" } else { "desktop-handoff-look" });
    let tone = if phone { Tone::Light } else { Tone::Accent };
    let fetch = pill("handoff-fetch", label, tone, height, !disabled, cx).w_full();
    // Built before the field borrows the app mutably.
    let results = match &handoff.fetched {
        Some(Ok(bundle)) => column()
            .child(heading(text("desktop-handoff-came")))
            .child(part_chips(handoff.parts, Some(bundle), cx))
            .child(detail(text("desktop-handoff-replace-detail")))
            .child(pill("handoff-take", text("desktop-handoff-take"), Tone::Accent, height, true, cx).w_full()),
        Some(Err(error)) => column().child(failure(error.clone())),
        None => column(),
    };
    // Translucent, so it stands out on the desktop card and on the phone's sheet alike.
    let field = div().h(px(56.)).w_full().px_4().rounded(px(8.)).text_size(px(18.)).flex().items_center()
        .bg(rgba(0xFFFFFF12)).border_1().border_color(rgba(0xFFFFFF1F));
    let field = field.child(input(app, "handoff-address", &address, "desktop-handoff-receive-code", window, cx).appearance(false));
    view.child(field).child(fetch).child(results)
}

fn part_chips(mut parts: Parts, bundle: Option<&Bundle>, cx: &mut Cx<'_>) -> Div {
    let available = bundle.map(|b| [b.profile.is_some(), !b.playlists.is_empty(), !b.liked.is_empty(),
        !b.kept.is_empty(), !b.heard.is_empty(), b.settings.is_some(), b.equalizer.is_some()]);
    let entries = [
        ("profile", "desktop-handoff-profile"), ("playlists", "desktop-playlists"),
        ("liked", "common-liked-songs"), ("library", "desktop-handoff-library"),
        ("history", "desktop-handoff-history"), ("settings", "common-settings"), ("equalizer", "common-equalizer"),
    ];
    row().children(entries.into_iter().enumerate().filter(|(index, _)| available.is_none_or(|present| present[*index]))
        .map(|(_, (id, label))| chip(
            format!("handoff-part:{id}"),
            text(label),
            parts.by_name(id).is_some_and(|value| *value),
            true,
            cx,
        )))
}

/// Spotify's filter chip: a selected chip turns white, and a part shows a check when chosen.
fn chip(id: String, label: impl Into<SharedString>, selected: bool, check: bool, cx: &mut Cx<'_>) -> Stateful<Div> {
    let action = id.clone();
    let press = cx.listener(move |app, _, _, cx| {
        app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
    });
    let view = div().id(id).h(px(32.)).px_3().flex().items_center().gap(px(6.)).rounded_full()
        .text_size(px(14.)).cursor_pointer().on_click(press);
    let view = if selected {
        view.bg(rgb(TEXT_PRIMARY)).text_color(rgb(0x000000)).font_weight(FontWeight::BOLD)
    } else {
        view.bg(rgba(0xFFFFFF12)).text_color(rgb(TEXT_PRIMARY)).font_weight(FontWeight::MEDIUM)
            .hover(|style| style.bg(rgba(0xFFFFFF1F)))
    };
    view.when(selected && check, |view| view.child(glyph("check", 12., 0x000000)))
        .child(label.into())
}

fn tabs(receiving: bool, cx: &mut Cx<'_>) -> Div {
    row()
        .child(chip("handoff-tab:send".into(), text("desktop-handoff-send"), !receiving, false, cx))
        .child(chip("handoff-tab:receive".into(), text("desktop-handoff-receive"), receiving, false, cx))
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Accent,
    Light,
    Outline,
}

/// A full pill: green for the main action, white for the phone's search, outline for secondary.
fn pill(id: &'static str, label: impl IntoElement, tone: Tone, height: f32, enabled: bool, cx: &mut Cx<'_>) -> Stateful<Div> {
    let press = cx.listener(move |app, _, _, cx| {
        app.dispatch(UiAction::Clicked { id: id.to_string() }, cx);
    });
    let view = div().id(id).h(px(height)).px_6().flex().items_center().justify_center().rounded_full()
        .font_weight(FontWeight::BOLD).text_size(px(if height >= 48. { 16. } else { 14. }))
        .when(enabled, |view| view.cursor_pointer().on_click(press));
    let view = match (tone, enabled) {
        (Tone::Outline, _) => view.border_1().border_color(rgba(0xFFFFFF47)).text_color(rgb(TEXT_PRIMARY))
            .hover(|style| style.border_color(rgb(TEXT_PRIMARY))),
        (_, false) => view.bg(rgba(0xFFFFFF1A)).text_color(rgba(0xFFFFFF4D)),
        (Tone::Accent, true) => view.bg(rgb(ACCENT)).text_color(rgb(0x000000))
            .hover(|style| style.bg(rgb(ACCENT_HOVER))),
        (Tone::Light, true) => view.bg(rgb(TEXT_PRIMARY)).text_color(rgb(0x000000)),
    };
    view.child(label)
}

fn copy_label() -> Div {
    row().gap(px(8.)).child(glyph("copy-pair", 16., TEXT_PRIMARY)).child(text("desktop-handoff-copy-short"))
}

fn close_button(cx: &mut Cx<'_>) -> Stateful<Div> {
    let press = cx.listener(|app, _, _, cx| {
        app.dispatch(UiAction::Clicked { id: "handoff-close".to_owned() }, cx);
    });
    div().id("handoff-close").group("handoff-close").size(px(32.)).flex().items_center().justify_center()
        .rounded_full().cursor_pointer().hover(|style| style.bg(rgba(0xFFFFFF1A))).on_click(press)
        .child(glyph("close", 16., TEXT_SECONDARY).group_hover("handoff-close", |style| style.text_color(rgb(TEXT_PRIMARY))))
}

/// The code under the phone's QR, large and spaced out, with the copy pill underneath.
fn code_card(code: &str, cx: &mut Cx<'_>) -> Div {
    // One line on the narrowest phone: a code reads as one thing, never split across lines.
    column().items_center().gap_3().p_4().w_full().rounded(px(12.)).bg(rgb(0x2A2A2A))
        .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).whitespace_nowrap().child(code.to_owned()))
        .child(pill("handoff-copy", copy_label(), Tone::Outline, 40., true, cx))
}

/// The desktop send card's right column: the phone and computer steps around the code.
fn offer_text(code: impl IntoElement) -> Div {
    column().flex_1().gap_2()
        .child(heading(text("desktop-handoff-with-phone")))
        .child(detail(text("desktop-handoff-scan-detail")))
        .child(divider())
        .child(detail(text("desktop-handoff-with-computer")))
        .child(code)
}

fn scan_card(cx: &mut Cx<'_>) -> Div {
    column().items_center().text_center().p_5().w_full().rounded(px(12.)).bg(rgb(0x1F1F1F))
        .child(div().size(px(72.)).rounded_full().bg(rgba(0xFFFFFF14)).flex().items_center().justify_center()
            .child(glyph("qr-code", 32., TEXT_PRIMARY)))
        .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).child(text("common-scan-title")))
        .child(detail(text("common-scan-where")))
        .child(pill("handoff-scan", row().gap(px(8.)).child(glyph("qr-code", 18., 0x000000)).child(text("common-scan-code")),
            Tone::Accent, 48., true, cx).w_full())
}

fn divider() -> Div {
    div().flex().items_center().gap(px(12.))
        .child(div().h(px(1.)).flex_1().bg(rgba(0xFFFFFF1A)))
        .child(div().text_size(px(12.)).text_color(rgb(TEXT_SECONDARY)).child(text("common-or")))
        .child(div().h(px(1.)).flex_1().bg(rgba(0xFFFFFF1A)))
}

fn waiting() -> Div {
    div().flex().items_center().gap(px(8.))
        .child(div().size(px(8.)).rounded_full().bg(rgb(ACCENT)))
        .child(detail(text("desktop-handoff-waiting")))
}

fn heading(label: impl Into<SharedString>) -> Div {
    div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(label.into())
}

fn phone_title(label: impl Into<SharedString>) -> Div {
    div().text_size(px(22.)).font_weight(FontWeight::BOLD).child(label.into())
}

fn failure(label: impl Into<SharedString>) -> Div {
    div().text_size(px(14.)).text_color(rgb(0xF15E6C)).child(label.into())
}
