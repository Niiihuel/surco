use super::*;

pub(super) fn recap(
    summary: &Summary,
    period: Period,
    scene: Scene,
    selected: Selection,
    viewer: &Viewer,
    app: &mut SurcoApp,
    cx: &mut Cx<'_>,
) -> Div {
    let tint = scene.tint;
    let elapsed = match scene.effect(selected) {
        Some((elapsed, Change::Select { .. })) => elapsed,
        _ => motion::ENTER,
    };
    let views = [
        ("common-replay-top-songs", &summary.top_songs),
        ("common-replay-top-artists", &summary.top_artists),
        ("mobile-replay-listening", &summary.top_songs),
    ];
    let (heading, ranked) = views[selected.index];
    let mut lines = Vec::new();
    let move_in = motion::enter(motion::progress(elapsed, 0., motion::PAGE));
    let mut card = col()
        .relative()
        .left(px(30. * (1. - move_in)))
        .opacity(0.48 + 0.52 * move_in)
        .gap_2()
        .p_4()
        .rounded(px(PANEL_RADIUS))
        .bg(rgb(PANEL))
        .child(
            div()
                .text_sm()
                .text_color(rgb(tint))
                .child(period_label(period)),
        )
        .child(title(text(heading), 23.));
    if selected.index == 2 {
        let metrics = [
            listening_time(summary.seconds),
            quantity(
                summary.plays as u64,
                localized!("common-replay-plays", count = summary.plays),
            ),
            quantity(
                summary.songs as u64,
                localized!("common-replay-songs", count = summary.songs),
            ),
            quantity(
                summary.artists as u64,
                localized!("common-replay-artists", count = summary.artists),
            ),
        ];
        lines.extend(metrics.iter().cloned());
        card = card.children(metrics);
    } else {
        card = card.child(
            div().flex().gap_1().children(
                ranked
                    .iter()
                    .take(5)
                    .map(|rank| artwork(app, &rank.track, 34., tint)),
            ),
        );
        for (index, rank) in ranked.iter().take(5).enumerate() {
            let value = if selected.index == 0 {
                &rank.track.title
            } else {
                &rank.track.artist
            };
            let line = format!("{}. {value}", index + 1);
            if selected.index == 0 {
                lines.push(format!("{line} · {}", rank.track.artist));
            } else {
                lines.push(line.clone());
            }
            card = card.child(div().text_sm().truncate().child(line));
        }
    }
    let covers = if selected.index == 2 {
        Vec::new()
    } else {
        ranked
            .iter()
            .take(5)
            .map(|rank| {
                rank.track
                    .artwork_url
                    .as_ref()
                    .and_then(|url| app.bridge.state.artwork.get(url))
                    .map(|art| art.bytes.clone())
            })
            .collect()
    };
    let poster = super::super::poster::Poster {
        period: period_label(period).to_string(),
        heading: text(heading).to_owned(),
        rows: lines,
        covers,
        tint,
    };
    let share = touch_control(
        Button::new("story-share")
            .primary()
            .small()
            .px_5()
            .bg(rgb(ACCENT))
            .text_color(rgb(BG))
            .font_weight(FontWeight::BOLD)
            .label(text("mobile-replay-share"))
            .on_click(cx.listener(move |_, _, _, cx| poster.clone().share(cx))),
    );
    col()
        .gap_3()
        .child(section_heading(text("mobile-replay-recap")))
        .child(card)
        .child(
            div().flex().flex_wrap().gap_2().children(
                [
                    "mobile-replay-songs-view",
                    "mobile-replay-artists-view",
                    "mobile-replay-stats-view",
                ]
                .into_iter()
                .enumerate()
                .map(|(index, label)| {
                    control(
                        format!("replay-recap-{index}"),
                        text(label),
                        selected.index == index,
                        viewer,
                        cx,
                        move |selection| selection.select(index, 1.),
                    )
                }),
            ),
        )
        .child(div().flex().flex_wrap().gap_2().child(share).child(action(
            "story-restart",
            text("mobile-replay-restart"),
            false,
            cx,
        )))
}
