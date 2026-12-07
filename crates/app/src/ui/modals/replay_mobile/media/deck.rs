use super::*;

const CARD_RADIUS: f32 = 13.;

pub(super) fn artists(
    summary: &Summary,
    scene: Scene,
    period: Period,
    selected: Selection,
    viewer: &Viewer,
    app: &mut SurcoApp,
    cx: &mut Cx<'_>,
) -> Div {
    let count = summary.top_artists.len().min(5);
    if count == 0 {
        return div();
    }
    let tint = scene.tint;
    let pack_width = (scene.side * 0.97).clamp(136., 224.);
    let pack_height = pack_width * 1.40;
    let card_width = pack_width * 0.88;
    let card_height = card_width * 1.32;
    let headline = section_heading(text("common-replay-top-artists"));
    let stage = div()
        .relative()
        .w_full()
        .h(px(pack_height + 36.))
        .overflow_hidden();
    let touch = object_input(viewer.clone(), count, Object::Deck, cx.weak_entity());

    if !selected.opened {
        return col()
            .items_center()
            .gap_3()
            .child(headline)
            .child(
                stage.child(
                    centered(pack_width, 16.)
                        .child(foil::envelope(
                            pack_width,
                            pack_height,
                            count,
                            period_label(period),
                        ))
                        .child(object_input(
                            viewer.clone(),
                            count,
                            Object::Deck,
                            cx.weak_entity(),
                        )),
                ),
            )
            .child(
                div()
                    .text_sm()
                    .text_center()
                    .text_color(rgb(MUTED))
                    .child(text("mobile-replay-rip-hint")),
            )
            .child(control(
                "replay-open-pack",
                text("mobile-replay-open-pack"),
                false,
                viewer,
                cx,
                Selection::open,
            ));
    }

    let index = count - 1 - selected.index.min(count - 1);
    let rank = &summary.top_artists[index];
    let effect = scene.effect(selected);
    let (flipped, projection) = if let Some((elapsed, Change::Flip)) = effect {
        let (turned, projection) = motion::card_projection(elapsed);
        (selected.flipped == turned, projection)
    } else {
        (selected.flipped, 1.)
    };
    let open_time = match effect {
        Some((elapsed, Change::Open)) => elapsed,
        _ => motion::PACK,
    };
    let opened = motion::enter(motion::progress(open_time, 0.74, 0.583));
    let settled = match effect {
        Some((elapsed, Change::Select { .. })) => {
            motion::enter(motion::progress(elapsed, 0., 0.283))
        }
        _ => 1.,
    };
    let spotlight = match effect {
        Some((elapsed, Change::Select { .. })) if index == 0 && elapsed < 1.20 => {
            motion::enter(motion::progress(elapsed, 0., 1.20))
        }
        _ => 1.,
    };
    let spin = (std::f32::consts::TAU * spotlight).cos();
    let width = card_width * projection * spin.abs().max(0.025);
    let drag = if scene.motion {
        selected.drag * 0.80
    } else {
        0.
    };
    let foil_motion = motion::enter(motion::progress(open_time, 0., 0.417));
    let foil_drop = motion::progress(open_time, 0.91, 0.43).powi(2);
    let foil_width = pack_width * (1. - foil_motion * 0.09);
    let foil_height = pack_height * (1. - foil_motion * 0.09);
    let glow =
        motion::progress(open_time, 0., 0.45) * (1. - motion::progress(open_time, 0.86, 0.45));
    let top = 34. + (1. - opened) * 102.;

    let face = if spin < 0. && spotlight < 0.78 {
        div()
            .w(px(card_width))
            .h(px(card_height))
            .rounded(px(CARD_RADIUS))
            .bg(rgb(BG))
            .flex()
            .items_center()
            .justify_center()
            .child(glyph("replay", 48., tint))
    } else {
        card(rank, index + 1, card_width, card_height, flipped, app)
    };
    let old_card = match effect {
        Some((elapsed, Change::Select { from, direction })) if elapsed < 0.167 => Some((
            count - 1 - from,
            direction,
            motion::progress(elapsed, 0., 0.167).powi(2),
        )),
        _ => None,
    };
    let stage = stage
        .child(
            div()
                .absolute()
                .inset_0()
                .opacity(glow * 0.74)
                .bg(linear_gradient(
                    182.,
                    linear_color_stop(rgb(MINT).opacity(0.0), 0.),
                    linear_color_stop(rgb(0xA196E5), 1.),
                )),
        )
        .children((1..=index.min(2)).rev().map(|depth| {
            centered(card_width, top - depth as f32 * 7.)
                .ml(px(-card_width * 0.5 + depth as f32 * (10. + 6. * settled)))
                .w(px(card_width))
                .h(px(card_height))
                .opacity(opened)
                .rounded(px(CARD_RADIUS))
                .bg(rgb(if depth == 1 { 0x70779a } else { 0x483c63 }))
                .shadow_md()
        }))
        .child(
            centered(width, top)
                .ml(px(-width * 0.5 + drag + 9. * (1. - settled)))
                .w(px(width))
                .h(px(card_height))
                .overflow_hidden()
                .rounded(px(CARD_RADIUS))
                .opacity(opened)
                .child(
                    div()
                        .relative()
                        .left(px((width - card_width) * 0.5))
                        .child(face),
                ),
        )
        .children(old_card.map(|(old, direction, phase)| {
            centered(card_width, 34. - phase * 18.)
                .ml(px(
                    -card_width * 0.5 - direction * phase * (card_width + 70.)
                ))
                .opacity(1. - phase)
                .child(card(
                    &summary.top_artists[old],
                    old + 1,
                    card_width,
                    card_height,
                    false,
                    app,
                ))
        }))
        .when(open_time < motion::PACK, |d| {
            d.child(
                centered(foil_width, 16. + foil_drop * (pack_height + 60.))
                    .opacity(1. - foil_drop)
                    .child(foil::envelope(
                        foil_width,
                        foil_height,
                        count,
                        period_label(period),
                    )),
            )
            .child(
                centered(pack_width, 21. - 35. * foil_motion - 58. * foil_drop)
                    .ml(px(-pack_width * 0.5 + 26. * foil_motion))
                    .opacity(1. - motion::progress(open_time, 0.97, 0.333))
                    .child(foil::tear_strip(pack_width)),
            )
        })
        .child(touch);

    col()
        .items_center()
        .gap_3()
        .child(headline)
        .child(stage)
        .child(
            div()
                .flex()
                .justify_center()
                .flex_wrap()
                .gap_2()
                .child(control(
                    "replay-flip-card",
                    text("mobile-replay-flip-card"),
                    false,
                    viewer,
                    cx,
                    Selection::flip,
                ))
                .when(count > 1, |d| {
                    d.child(control(
                        "replay-next-card",
                        text("mobile-replay-next-card"),
                        false,
                        viewer,
                        cx,
                        move |selection| selection.turn(count, true),
                    ))
                }),
        )
}

fn centered(width: f32, top: f32) -> Div {
    div()
        .absolute()
        .left(relative(0.5))
        .ml(px(-width * 0.5))
        .top(px(top))
}

fn card(
    rank: &Ranked,
    place: usize,
    width: f32,
    height: f32,
    back: bool,
    app: &mut SurcoApp,
) -> Div {
    let ink = 0x181426;
    let pale = if place == 1 { 0xF5D6A0 } else { 0xD0C7EE };
    let body = col()
        .relative()
        .gap_2()
        .w(px(width))
        .h(px(height))
        .rounded(px(CARD_RADIUS))
        .overflow_hidden()
        .p_3()
        .justify_between()
        .text_color(rgb(ink))
        .bg(linear_gradient(
            157.,
            linear_color_stop(rgb(pale), 0.),
            linear_color_stop(rgb(0xA4BFCE), 1.),
        ));
    let top = div()
        .flex()
        .justify_between()
        .items_center()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .child("Surco Replay")
        .child(format!("#{place:02}"));
    let name = div()
        .font_family("Dela Gothic One")
        .text_size(px((width * 0.112).min(25.)))
        .line_height(px((width * 0.138).min(32.)))
        .max_w_full()
        .line_clamp(2)
        .child(rank.track.artist.clone());
    let figures = div()
        .flex()
        .flex_col()
        .gap_1()
        .w_full()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .border_t_1()
        .border_color(rgba(0x18142650))
        .pt_2()
        .child(quantity(
            rank.plays as u64,
            localized!("common-replay-plays", count = rank.plays),
        ))
        .child(quantity(
            rank.minutes,
            localized!("common-replay-minutes", count = rank.minutes),
        ));
    if back {
        body.child(top).child(name).child(figures)
    } else {
        let photo = width.min(height) * 0.63;
        body.child(top)
            .child(
                div()
                    .mx_auto()
                    .p(px(3.))
                    .rounded_full()
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(rgb(0xFAF4DE), 0.),
                        linear_color_stop(rgb(0x6B7092), 1.),
                    ))
                    .child(artist_art(app, &rank.track, photo, ink)),
            )
            .child(name)
    }
}
