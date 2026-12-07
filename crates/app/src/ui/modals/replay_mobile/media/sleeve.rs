use super::*;

pub(super) fn albums(
    summary: &Summary,
    scene: Scene,
    selected: Selection,
    viewer: &Viewer,
    app: &mut SurcoApp,
    cx: &mut Cx<'_>,
) -> Div {
    let Scene { side, tint, .. } = scene;
    let count = summary.top_albums.len().min(5);
    let Some(rank) = summary.top_albums.get(selected.index) else {
        return div();
    };
    let next = (selected.index + 1) % count;
    let (old, settle, direction, caption) = match scene.effect(selected) {
        Some((elapsed, Change::Select { from, direction })) => (
            Some((from, motion::progress(elapsed, 0., 0.170).powi(2))),
            motion::enter(motion::progress(elapsed, 0.10, 0.250)),
            direction,
            motion::progress(elapsed, 0.130, 0.290),
        ),
        _ => (None, 1., 1., 1.),
    };
    let drag = if scene.motion { selected.drag } else { 0. };
    let sleeve = div()
        .relative()
        .w_full()
        .h(px(side + 20.))
        .overflow_hidden()
        .when(count > 1, |d| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(24.))
                    .opacity(0.64)
                    .child(artwork(app, &summary.top_albums[next].track, side, tint)),
            )
        })
        .child(
            div()
                .absolute()
                .left(px(12. * (1. - settle) * direction + drag))
                .top(px(20. * settle))
                .child(artwork(app, &rank.track, side, tint)),
        )
        .children(
            old.filter(|(_, phase)| *phase < 1.)
                .and_then(|(from, phase)| {
                    Some(
                        div()
                            .absolute()
                            .left(px(-direction * phase * (side + 80.)))
                            .top(px(20. - 18. * phase))
                            .opacity(1. - phase)
                            .child(artwork(
                                app,
                                &summary.top_albums.get(from)?.track,
                                side,
                                tint,
                            )),
                    )
                }),
        )
        .child(object_input(
            viewer.clone(),
            count,
            Object::Sleeve,
            cx.weak_entity(),
        ));
    col()
        .gap_3()
        .child(section_heading(text("mobile-replay-albums")))
        .child(sleeve)
        .child(
            col()
                .gap_1()
                .opacity(0.30 + 0.70 * caption)
                .child(track_name(
                    rank.track.album.as_deref().unwrap_or(&rank.track.title),
                    &rank.track.artist,
                ))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(tint))
                        .child(rank_caption(rank)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(action(
                    format!("story-album:{}", selected.index),
                    text("mobile-replay-preview"),
                    false,
                    cx,
                ))
                .when(count > 1, |d| {
                    d.child(control(
                        "replay-next-sleeve",
                        text("mobile-replay-next-album"),
                        false,
                        viewer,
                        cx,
                        move |selection| selection.turn(count, true),
                    ))
                }),
        )
}
