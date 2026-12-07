use surco_engine::replay::Step;

use super::*;

pub(super) fn stat(
    step: Step,
    summary: &Summary,
    name: &str,
    elapsed: f32,
    motion: bool,
    scene: media::Scene,
    app: &mut SurcoApp,
) -> Div {
    let media::Scene {
        side: art_size,
        tint: accent,
        ..
    } = scene;
    let body = div().flex().flex_col().gap_4();
    match step {
        Step::Intro => body
            .items_center()
            .text_center()
            .gap_4()
            .child(title(text("common-replay"), 43.))
            .when(!name.is_empty(), |d| {
                d.child(
                    div()
                        .text_xl()
                        .truncate()
                        .max_w_full()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(accent))
                        .child(name.to_owned()),
                )
            })
            .child(
                div()
                    .text_color(rgb(MUTED))
                    .child(text("mobile-replay-intro")),
            ),
        Step::FirstPlay => {
            let Some((date, track)) = &summary.first_play else {
                return body;
            };
            body.items_center()
                .text_center()
                .child(section_heading(text("mobile-replay-first")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_color(rgb(accent))
                        .child(date.format("%d/%m/%Y").to_string())
                        .child(clock(date.time(), elapsed, motion)),
                )
                .child(media::artwork(app, track, art_size, accent))
                .child(media::track_name(&track.title, &track.artist))
        }
        Step::Minutes => {
            let p = if motion {
                motion::count(motion::progress(elapsed, 0., motion::COUNT))
            } else {
                1.
            };
            let seconds = (summary.seconds as f64 * f64::from(p)).round() as u64;
            body.items_center()
                .text_center()
                .child(
                    div()
                        .font_family("Dela Gothic One")
                        .text_size(px(art_size.min(if summary.minutes >= 10_000 {
                            63.
                        } else {
                            90.
                        })))
                        .line_height(px(art_size.min(if summary.minutes >= 10_000 {
                            63.
                        } else {
                            90.
                        }) * 1.22))
                        .text_color(rgb(accent))
                        .child(super::super::replay::grouped(if summary.seconds < 60 {
                            seconds
                        } else {
                            seconds / 60
                        })),
                )
                .child(
                    div()
                        .text_color(rgb(PAPER))
                        .child(text(if summary.seconds < 60 {
                            "mobile-replay-seconds-unit"
                        } else {
                            "mobile-replay-minutes-unit"
                        })),
                )
                .child(
                    div()
                        .opacity(if motion {
                            0.35 + 0.65 * motion::progress(elapsed, 1.35, 0.770)
                        } else {
                            1.
                        })
                        .child(
                            div()
                                .flex()
                                .gap_4()
                                .flex_wrap()
                                .justify_center()
                                .text_sm()
                                .text_color(rgb(MUTED))
                                .child(quantity(
                                    summary.plays as u64,
                                    localized!("common-replay-plays", count = summary.plays),
                                ))
                                .child(quantity(
                                    summary.songs as u64,
                                    localized!("common-replay-songs", count = summary.songs),
                                )),
                        ),
                )
        }
        Step::Hours => {
            let max = summary.hours.iter().copied().max().unwrap_or(1).max(1);
            body.child(title(text("common-replay-when"), 32.))
                .children(
                    replay::part_of_day(&summary.hours)
                        .map(|part| div().text_color(rgb(MUTED)).child(text(part))),
                )
                .child(div().flex().gap(px(3.)).items_end().h(px(116.)).children(
                    summary.hours.iter().map(|hours| {
                        div()
                            .flex_1()
                            .h(px(3. + 106. * *hours as f32 / max as f32))
                            .rounded_t(px(3.))
                            .bg(rgb(if *hours == max { accent } else { 0x526584 }))
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .children(["00:00", "06:00", "12:00", "18:00", "23:00"]),
                )
        }
        Step::Facts => body
            .child(title(text("common-replay-highlights"), 32.))
            .when(summary.streak > 1, |d| {
                d.child(fact(
                    localized!("common-replay-days", count = summary.streak),
                    text("common-replay-streak-title"),
                    accent,
                ))
            })
            .children(summary.busiest_day.map(|(date, minutes)| {
                fact(
                    date.format("%d/%m/%Y").to_string(),
                    localized!("mobile-replay-busiest", minutes = minutes),
                    accent,
                )
            }))
            .children(summary.on_repeat.as_ref().map(|(track, times)| {
                fact(
                    track.title.clone(),
                    localized!("common-replay-on-repeat-line", times = *times),
                    accent,
                )
            })),
        _ => body,
    }
}

fn clock(time: chrono::NaiveTime, elapsed: f32, animated: bool) -> Div {
    use chrono::Timelike;
    let digit_pair = |value: u32, delay: f32| {
        let phase = if animated {
            motion::camera(motion::progress(elapsed, delay, 0.250))
        } else {
            1.
        };
        div().h(px(24.)).overflow_hidden().child(
            div()
                .relative()
                .top(px((1. - phase) * 24.))
                .line_height(px(24.))
                .child(format!("{value:02}")),
        )
    };
    div()
        .flex()
        .items_center()
        .font_weight(FontWeight::BOLD)
        .child(digit_pair(time.hour(), 0.125))
        .child(":")
        .child(digit_pair(time.minute(), 0.230))
}

fn fact(value: String, label: impl Into<SharedString>, accent: u32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .pb_3()
        .border_b_1()
        .border_color(rgb(0x38445d))
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(accent))
                .truncate()
                .child(value),
        )
        .child(div().text_sm().text_color(rgb(MUTED)).child(label.into()))
}
