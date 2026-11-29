use surco_engine::handoff::{Bundle, Parts};

use super::*;

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else { return column() };
    let receiving = handoff.receiving;
    let mut view = column().child(title(text("desktop-handoff")))
        .child(detail(text("desktop-handoff-detail")))
        .child(row().child(button("handoff-tab:send", text("desktop-handoff-send"), cx).selected(!receiving))
            .child(button("handoff-tab:receive", text("desktop-handoff-receive"), cx).selected(receiving)));
    if receiving {
        view = view.child(receive(app, window, cx));
    } else {
        let parts = handoff.parts;
        match &handoff.offer {
            Some(Ok((offer, qr))) => {
                let code = offer.code.clone();
                let qr = qr.clone();
                view = view.child(detail(text("desktop-handoff-computer-detail")))
                    .child(row().child(title(code)).child(button("handoff-copy", text("desktop-handoff-copy"), cx)));
                if let Some(qr) = qr {
                    view = view.child(img(app.image_for(&qr)).size(px(150.)).object_fit(ObjectFit::Contain))
                        .child(detail(text("desktop-handoff-phone-detail")));
                }
            }
            Some(Err(error)) => {
                view = view.child(detail(error.clone()))
                    .child(button("handoff-tab:send", text("common-retry"), cx));
            }
            None => view = view.child(detail(text("desktop-handoff-starting"))),
        }
        view = view.child(section(text("desktop-handoff-what")).child(part_buttons(parts, None, cx)));
    }
    view.child(actions().child(button("handoff-close", text("common-close"), cx)))
}

pub(super) fn receive(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(handoff) = &app.bridge.state.handoff else { return column() };
    let address = handoff.address.clone();
    let fetching = handoff.fetching;
    let mut view = column().child(detail(text("desktop-handoff-receive-detail")));
    match &handoff.fetched {
        Some(Ok(bundle)) => {
            view = view.child(section(text("desktop-handoff-came"))
                .child(part_buttons(handoff.parts, Some(bundle), cx))
                .child(detail(text("desktop-handoff-replace-detail")))
                .child(primary_button("handoff-take", text("desktop-handoff-take"), cx)));
        }
        Some(Err(error)) => view = view.child(detail(error.clone())),
        None => {}
    }
    view.child(input(app, "handoff-address", &address, "desktop-handoff-receive-code", window, cx))
        .child(button("handoff-fetch", text(if fetching { "desktop-handoff-fetching" } else { "desktop-handoff-look" }), cx)
            .disabled(fetching || address.trim().is_empty()))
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
