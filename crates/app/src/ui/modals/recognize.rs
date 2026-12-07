use super::*;

pub(super) fn render(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let mut view = column()
        .child(title(text("common-recognize-title")))
        .child(detail(text("common-recognize-detail")));
    if let Some((level, seconds)) = app.bridge.state.hearing {
        view = view.child(
            section(localized!(
                "common-recognize-listening",
                seconds = seconds.floor() as u32
            ))
            .child(meter(level))
            .child(button("recognize-stop", text("common-recognize-stop"), cx)),
        );
    } else {
        view = view.child(row().child(primary_button(
            "recognize-again",
            text("common-recognize-start"),
            cx,
        )));
    }
    match app.bridge.state.recognized.clone() {
        Some(Ok(Some(track))) => {
            let image = app.cover(track.cover.as_deref());
            view = view.child(
                section(text("common-recognize-found"))
                    .child(
                        row().child(cover(image, px(80.0))).child(
                            column()
                                .child(track.title)
                                .child(detail(track.artist))
                                .children(track.album.map(detail)),
                        ),
                    )
                    .child(row().child(primary_button(
                        "recognized-search",
                        text("common-recognize-search"),
                        cx,
                    ))),
            );
        }
        Some(Ok(None)) => view = view.child(detail(text("common-recognize-unknown"))),
        Some(Err(error)) => {
            view = view.child(section(text("common-recognize-failed")).child(detail(error)))
        }
        None => {}
    }
    let history = &app.bridge.state.collection.recognized;
    if !history.is_empty() {
        let mut list = section(text("common-recognize-lately"));
        for (index, track) in history.iter().enumerate() {
            list = list.child(row().child(button(
                format!("recognized:{index}"),
                format!("{} · {}", track.title, track.artist),
                cx,
            )));
        }
        view = view.child(list);
    }
    view
}
