use surco_engine::replay::{self, Period, Ranked, Step, Summary};

use super::*;

pub(super) fn render(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let period = app.bridge.state.replay_period;
    let summary = app.bridge.state.replay();
    let page = column().child(title(text("common-replay")))
        .child(row().children(Period::ALL.into_iter().map(|choice| button(
            format!("replay-period:{}", choice.slug()), text(&format!("common-replay-{}", choice.slug())), cx,
        ).selected(choice == period))));
    if summary.plays == 0 {
        return page.child(section(text("common-replay-empty")).child(detail(text("common-replay-empty-detail"))));
    }
    page.child(row().child(primary_button("replay-story", text("common-replay-story"), cx)))
        .child(minutes(&summary)).child(ranking(&summary.top_artists, true, false, app, cx))
        .child(ranking(&summary.top_songs, false, false, app, cx))
        .child(clock(&summary)).child(facts(&summary))
}

pub(super) fn story(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let Some(story) = app.bridge.state.replay_story else { return column() };
    let summary = app.bridge.state.replay();
    let cards = summary.story();
    let card = match cards.get(story.step) {
        Some(Step::Intro) => section(text("common-replay")).child(title(localized!("common-replay-plays", count = summary.plays))),
        Some(Step::Minutes) => minutes(&summary),
        Some(Step::TopArtist) => ranking(&summary.top_artists[..1], true, true, app, cx),
        Some(Step::Songs) => ranking(&summary.top_songs, false, true, app, cx),
        Some(Step::Artists) => ranking(&summary.top_artists, true, true, app, cx),
        Some(Step::Hours) => clock(&summary),
        Some(Step::Facts) => facts(&summary),
        Some(Step::Tops) => column().child(ranking(&summary.top_artists[..summary.top_artists.len().min(3)], true, true, app, cx))
            .child(ranking(&summary.top_songs[..summary.top_songs.len().min(3)], false, true, app, cx)),
        None => section(text("common-replay-empty")),
    };
    column().child(row().justify_between().child(title(text("common-replay")))
        .child(button("story-close", text("common-close"), cx)))
        .child(meter((story.step + 1) as f32 / cards.len().max(1) as f32))
        .child(card)
        .child(actions().child(button("story-back", text("common-back"), cx).disabled(story.step == 0))
            .child(button("story-pause", text(if story.paused.is_some() { "common-replay-story-go-on" } else { "common-replay-story-hold" }), cx))
            .child(primary_button("story-next", text(if story.step + 1 < cards.len() { "desktop-next" } else { "common-close" }), cx)))
}

fn minutes(summary: &Summary) -> Div {
    section(text("common-replay-minutes-title"))
        .child(div().text_3xl().font_family(DISPLAY_FONT).child(localized!("common-replay-minutes", count = summary.minutes)))
        .child(row().child(detail(localized!("common-replay-songs", count = summary.songs)))
            .child(detail(localized!("common-replay-artists", count = summary.artists))))
}

fn ranking(ranked: &[Ranked], artists: bool, story: bool, app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let mut view = section(text(if artists { "common-replay-top-artists" } else { "common-replay-top-songs" }));
    for (index, rank) in ranked.iter().enumerate() {
        let label = if artists { rank.track.artist.clone() } else { format!("{} · {}", rank.track.title, rank.track.artist) };
        let id = match (story, artists) {
            (true, true) => "story-artist", (true, false) => "story-song",
            (false, true) => "replay-artist", (false, false) => "replay-song",
        };
        let image = app.cover(rank.track.artwork_url.as_deref());
        view = view.child(row().child(detail(format!("{:02}", index + 1))).child(cover(image, px(42.0)))
            .child(column().gap_0().child(button(format!("{id}:{index}"), label, cx))
                .child(detail(localized!("common-replay-song-heard", plays = rank.plays, minutes = rank.minutes)))));
    }
    view
}

fn clock(summary: &Summary) -> Div {
    let peak = summary.hours.iter().copied().max().unwrap_or(0).max(1) as f32;
    let chart = div().h(px(100.0)).flex().items_end().gap_1()
        .children(summary.hours.into_iter().map(|minutes| div().flex_1().rounded_sm().bg(rgb(ACCENT))
            .h(px(2.0 + 98.0 * minutes as f32 / peak))));
    section(text("common-replay-when")).child(chart)
        .child(row().justify_between().child(detail("00:00")).child(detail("06:00"))
            .child(detail("12:00")).child(detail("18:00")).child(detail("23:00")))
        .children(replay::part_of_day(&summary.hours).map(|part| detail(text(part))))
}

fn facts(summary: &Summary) -> Div {
    let mut view = section(text("common-replay-highlights"))
        .child(row().child(title(summary.streak.to_string())).child(detail(text("common-replay-streak-title"))));
    if let Some((date, minutes)) = summary.busiest_day {
        view = view.child(detail(format!("{} · {date} · {}", text("common-replay-busiest-title"), localized!("common-minutes", minutes = minutes))));
    }
    if let Some((track, times)) = &summary.on_repeat {
        view = view.child(row().child(text("common-replay-on-repeat-title")).child(detail(track.title.clone()))
            .child(detail(localized!("common-replay-on-repeat-line", times = *times))));
    }
    view
}
