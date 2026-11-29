use surco_engine::state::{share_link, Confirm};

use super::*;

pub(super) fn render(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let Some(crop) = &app.bridge.state.cropping else { return column() };
    let raster = crop.image.clone();
    let (width, height) = (crop.width.max(1) as f32, crop.height.max(1) as f32);
    let (x, y, zoom, side) = (crop.x, crop.y, crop.zoom, crop.side());
    let scale = 250.0 / width.max(height);
    let (w, h, frame) = (width * scale, height * scale, side * scale);
    let image = app.image_for(&raster);
    column().child(title(text("common-crop-title")))
        .child(detail(text("common-crop-detail")))
        .child(div().flex().justify_center().child(div().relative().w(px(w)).h(px(h)).overflow_hidden()
            .child(img(image).size_full().object_fit(ObjectFit::Fill))
            .child(div().absolute().left(px(x * w - frame / 2.0)).top(px(y * h - frame / 2.0))
                .size(px(frame)).border_2().border_color(rgb(TEXT_PRIMARY)))))
        .child(row().child(detail(text("common-crop-move")))
            .child(position("left", "←", x - 0.04, y, cx))
            .child(position("right", "→", x + 0.04, y, cx))
            .child(position("up", "↑", x, y - 0.04, cx))
            .child(position("down", "↓", x, y + 0.04, cx)))
        .child(row().child(detail(text("common-crop-zoom")))
            .child(adjust("crop-zoom", format!("{:.0}%", (1.0 - zoom * 0.75) * 100.0), zoom, 0.0, 1.0, 0.05, cx)))
        .child(actions().child(button("crop-cancel", text("common-cancel"), cx))
            .child(primary_button("crop-done", text("common-crop-done"), cx)))
}

fn position(direction: &str, label: &str, x: f32, y: f32, cx: &mut Cx<'_>) -> Button {
    Button::new(format!("crop-area:{direction}")).small().ghost().label(label.to_owned())
        .on_click(cx.listener(move |app, _, _, cx| app.dispatch(UiAction::AreaSliderChanged {
            id: "crop-area".into(), x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 1.0), committed: true,
        }, cx)))
}

pub(super) fn share(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let Some(track) = app.bridge.state.sharing.clone() else { return column() };
    let url = share_link(&track);
    let copied = app.bridge.state.copied;
    let playing = app.bridge.state.player.playing && app.bridge.state.current().is_some_and(|current| current.id == track.id);
    let image = app.cover(track.artwork_url.as_deref());
    column().child(title(text("desktop-share")))
        .child(row().child(cover(image, px(100.0)))
            .child(column().child(track.title).child(detail(track.artist))
                .child(button("share-card", text(if playing { "common-pause" } else { "common-play" }), cx))))
        .child(detail(text("desktop-share-detail")))
        .child(detail(url))
        .child(actions().child(button("share-close", text("common-close"), cx))
            .child(primary_button("share-copy", text(if copied { "common-link-copied" } else { "desktop-copy-link" }), cx)))
}

pub(super) fn confirm(state: &State, cx: &mut Cx<'_>) -> Div {
    let (message, description) = match state.confirm {
        Some(Confirm::DeletePlaylist(id)) => {
            let name = state.collection.playlist(id).map_or(text("desktop-this-playlist"), |list| list.name.as_str());
            (localized!("desktop-delete-playlist-title", name = name), "desktop-delete-playlist-detail")
        }
        Some(Confirm::ClearDownloads) => (text("desktop-clear-downloads-title").to_owned(), "desktop-clear-downloads-detail"),
        Some(Confirm::ClearRecent) => (text("desktop-clear-recent-title").to_owned(), "desktop-clear-recent-detail"),
        Some(Confirm::ClearQueue) => (text("desktop-clear-queue-title").to_owned(), "desktop-clear-queue-detail"),
        None => return column(),
    };
    column().child(title(message)).child(detail(text(description)))
        .child(actions().child(button("confirm-cancel", text("common-cancel"), cx))
            .child(Button::new("confirm-yes").danger().small().label(text("desktop-confirm"))
                .on_click(cx.listener(|app, _, _, cx| app.dispatch(UiAction::Clicked { id: "confirm-yes".into() }, cx)))))
}
