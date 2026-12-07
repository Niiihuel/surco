//! Closing & atmospheric Wrapped slides:
//! - MusicPlace reveal with floating song chips (03:31–03:37)
//! - Bonus / Time Machine highlight card (04:51–04:53)
//! - FinaleTease ("2026" -> "Uf, qué año", 04:55–05:01)
//! - Summary 3-card Share Poster Carousel (05:02–05:07)

use std::sync::Arc;

use gpui_kit::{prelude::*, *};
use surco_engine::wrapped::WrappedReport;

use crate::icons::bundled_glyph;

use super::super::{
    motion::{self, phase},
    slides::{grouped, hours_phrase},
    story::{art, WrappedStory},
    tokens::{SlidePalette, TypeRole, WHITE},
};

/// Atmospheric `Tu lugar musical` slide with glowing floating song chips (03:31–03:37).
pub(in crate::ui::modals::wrapped) fn music_place_slide(
    report: &WrappedReport,
    chip_covers: &[Option<Arc<Image>>],
    t: f32,
    width: Pixels,
) -> Div {
    let Some(place) = report.music_place.as_ref() else {
        return div();
    };
    let ink = SlidePalette::Lime.ink();
    let title_in = phase(t, motion::TITLE);
    let card_in = phase(t, (0.40, 0.50));
    let detail_in = phase(t, motion::DETAIL);

    let chips = report
        .top_tracks
        .iter()
        .take(2)
        .enumerate()
        .map(|(i, song)| {
            let cover = chip_covers.get(i).cloned().flatten();
            let offset_x = if i == 0 { -14. } else { 14. };
            let float_y = ((t * 1.4 + i as f32 * 2.1).sin()) * 4.;
            div()
                .relative()
                .left(px(offset_x))
                .top(px(float_y))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(12.))
                .bg(rgba(0x16161cd9))
                .border_1()
                .border_color(rgba(0xc5f06d66))
                .shadow_lg()
                .flex()
                .items_center()
                .gap(px(10.))
                .max_w(width * 0.82)
                .child(art(cover, px(36.), px(36.), px(4.)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .text_left()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(WHITE))
                                .truncate()
                                .child(song.item.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgba(0xfaf9f6aa))
                                .truncate()
                                .child(song.item.artist.clone()),
                        ),
                )
        });

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.))
        .child(
            div()
                .relative()
                .top(px(14. * (1. - title_in)))
                .opacity(title_in)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .child(
                    TypeRole::Body
                        .apply(div(), width)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(14.))
                        .text_color(ink)
                        .child("Tu lugar musical"),
                )
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(28.))
                        .line_height(px(32.))
                        .text_color(ink)
                        .child(format!("{}, {}", place.city, place.country)),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(16. * (1. - card_in)))
                .opacity(card_in)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .py(px(12.))
                .children(chips),
        )
        .child(
            TypeRole::Body
                .apply(div(), width)
                .w(relative(0.88))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(rgba(0xfaf9f6d9))
                .opacity(detail_in)
                .child(place.reason.clone()),
        )
}

/// RadialWarp highlight slide (video 04:44–04:53): streak + most-repeated song + year pill.
pub(in crate::ui::modals::wrapped) fn bonus_slide(
    report: &WrappedReport,
    highlight_cover: Option<Arc<Image>>,
    t: f32,
    width: Pixels,
) -> Div {
    let ink = SlidePalette::Lavender.ink();
    let title_in = phase(t, motion::TITLE);
    let card_in = phase(t, (0.45, 0.45));
    let detail_in = phase(t, motion::DETAIL);
    let year = report.period.year();
    let side = (f32::from(width) * 0.48).clamp(132., 184.);

    let headline_detail = match report.highlights.most_repeated.as_ref() {
        Some((track, count)) => format!(
            "Mantuviste una racha de {} días seguidos y pusiste {} de {} en bucle {} veces en un mismo día.",
            report.highlights.streak_days, track.title, track.artist, count
        ),
        None => format!(
            "Mantuviste una racha de {} días seguidos escuchando música en {year}.",
            report.highlights.streak_days
        ),
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.))
        .child(
            div()
                .relative()
                .top(px(14. * (1. - title_in)))
                .opacity(title_in)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(
                    TypeRole::Body
                        .apply(div(), width)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(14.))
                        .text_color(ink)
                        .child("Y una cosa más"),
                )
                .child(
                    TypeRole::Display
                        .apply(div(), width)
                        .text_size(px(44.))
                        .line_height(px(46.))
                        .text_color(ink)
                        .child(format!("{} días", report.highlights.streak_days)),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(16. * (1. - card_in)))
                .opacity(card_in)
                .rounded(px(10.))
                .p(px(4.))
                .border_1()
                .border_color(rgba(0x8e95f766))
                .bg(rgba(0x161620cc))
                .shadow_lg()
                .child(art(highlight_cover, px(side), px(side), px(6.))),
        )
        .child(
            TypeRole::Body
                .apply(div(), width)
                .w(relative(0.88))
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(rgba(0xfaf9f6d9))
                .opacity(detail_in)
                .child(headline_detail),
        )
        .child(
            div()
                .opacity(detail_in)
                .px(px(14.))
                .py(px(5.))
                .rounded_full()
                .bg(rgba(0x262630cc))
                .border_1()
                .border_color(rgba(0x8e95f744))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(ink)
                .child(year.to_string()),
        )
}

/// FinaleTease (04:55–05:01): glowing "2026" emblem fading into "Uf, qué año" + "Ahora disfrutá de tus logros."
pub(in crate::ui::modals::wrapped) fn finale_tease_slide(
    year: u16,
    t: f32,
    width: Pixels,
) -> Div {
    let ink = SlidePalette::Lavender.ink();
    let badge_in = phase(t, (0.05, 0.45));
    let badge_out = 1. - phase(t, (1.15, 0.35));
    let text_in = phase(t, (1.35, 0.45));
    let sub_in = phase(t, (1.75, 0.35));

    if badge_out > 0.02 {
        div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .opacity(badge_in * badge_out)
            .child(bundled_glyph("brand-mark", 52., SlidePalette::Lime.hex()))
            .child(
                TypeRole::Display
                    .apply(div(), width)
                    .text_size(px(58.))
                    .line_height(px(60.))
                    .text_color(SlidePalette::Lime.ink())
                    .child(year.to_string()),
            )
    } else {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .relative()
                    .top(px(14. * (1. - text_in)))
                    .opacity(text_in)
                    .child(
                        TypeRole::Headline
                            .apply(div(), width)
                            .text_size(px(28.))
                            .line_height(px(32.))
                            .text_color(ink)
                            .child("Uf, qué año"),
                    ),
            )
            .child(
                TypeRole::Body
                    .apply(div(), width)
                    .text_size(px(15.))
                    .text_color(ink)
                    .opacity(sub_in)
                    .child("Ahora disfrutá de tus logros."),
            )
    }
}

/// Summary 3-card Share Poster Carousel (video 05:02–05:07):
/// Card 0: "Tu año musical" (Hero cover + 2-col Top artistas / Top canciones + Minutos / Top género)
/// Card 1: "Tus momentos destacados" (Overlapping covers + 2x2 highlight grid)
/// Card 2: "Tu yo musical" (Glowing circular avatar + Edad musical / Top género / Lugar musical)
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn summary_carousel(
    report: &WrappedReport,
    hero_cover: Option<Arc<Image>>,
    highlight_covers: &[Option<Arc<Image>>],
    field_bg: Option<Arc<RenderImage>>,
    page: usize,
    t: f32,
    width: Pixels,
    frame_height: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let page = page.min(2);
    let titles = ["Tu año musical", "Tus momentos destacados", "Tu yo musical"];
    let title_in = phase(t, motion::TITLE);
    let card_w = (f32::from(width) * 0.88)
        .min(f32::from(frame_height) * 0.45)
        .clamp(240., 324.);
    let card_h = (card_w * 1.44).min(f32::from(frame_height) * 0.58);
    let accent = match page {
        0 => SlidePalette::Coral.ink(),
        1 => SlidePalette::Lavender.ink(),
        _ => SlidePalette::Lime.ink(),
    };

    let poster_body = match page {
        0 => summary_card_year(report, hero_cover, field_bg, card_w, card_h),
        1 => summary_card_highlights(report, highlight_covers, field_bg, card_w, card_h),
        _ => summary_card_identity(report, hero_cover, field_bg, card_w, card_h),
    };

    let dots = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .pt(px(6.))
        .child(
            div()
                .id("wrapped-summary-prev")
                .cursor_pointer()
                .p_1()
                .opacity(if page > 0 { 0.9 } else { 0.25 })
                .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                    if event.standard_click() {
                        story.turn_summary_page(false, cx);
                    }
                    cx.stop_propagation();
                }))
                .child(bundled_glyph("chevron-left", 14., WHITE)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .children((0..3).map(|dot| {
                    let active = dot == page;
                    div()
                        .id(("wrapped-summary-dot", dot))
                        .cursor_pointer()
                        .w(px(if active { 14. } else { 6. }))
                        .h(px(6.))
                        .rounded_full()
                        .bg(rgba(if active { 0xfaf9f6ff } else { 0xfaf9f64d }))
                        .on_click(cx.listener(move |story, event: &ClickEvent, _, cx| {
                            if event.standard_click() {
                                story.set_summary_page(dot, cx);
                            }
                            cx.stop_propagation();
                        }))
                })),
        )
        .child(
            div()
                .id("wrapped-summary-next")
                .cursor_pointer()
                .p_1()
                .opacity(if page < 2 { 0.9 } else { 0.25 })
                .on_click(cx.listener(|story, event: &ClickEvent, _, cx| {
                    if event.standard_click() {
                        story.turn_summary_page(true, cx);
                    }
                    cx.stop_propagation();
                }))
                .child(bundled_glyph("chevron-right", 14., WHITE)),
        );

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .relative()
                .top(px(12. * (1. - title_in)))
                .opacity(title_in)
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(21.))
                        .line_height(px(25.))
                        .text_color(accent)
                        .child(titles[page]),
                ),
        )
        .child(poster_body)
        .child(dots)
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgba(0xfaf9f6a8))
                .child("Deslizá para ver más…"),
        )
}

fn poster_frame(width: f32, height: f32, field_bg: Option<Arc<RenderImage>>) -> Div {
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .rounded(px(16.))
        .overflow_hidden()
        .bg(rgb(0x16161a))
        .border_1()
        .border_color(rgba(0xfaf9f624))
        .shadow_lg()
        .children(field_bg.map(|image| {
            img(image)
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(height * 0.44))
                .object_fit(ObjectFit::Cover)
                .opacity(0.62)
        }))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(height * 0.46))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x16161a14), 0.),
                    linear_color_stop(rgb(0x16161a), 1.),
                )),
        )
}

fn poster_footer(year: u16, accent: u32) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .pt(px(6.))
        .border_t_1()
        .border_color(rgba(0xfaf9f618))
        .child(bundled_glyph("brand-mark", 16., accent))
        .child(
            div()
                .font_family(TypeRole::Display.family())
                .text_size(px(10.))
                .text_color(rgb(accent))
                .child(format!("SURCO WRAPPED {year}")),
        )
}

/// Card 0: "Tu año musical" (video 05:03).
fn summary_card_year(
    report: &WrappedReport,
    hero: Option<Arc<Image>>,
    field_bg: Option<Arc<RenderImage>>,
    width: f32,
    height: f32,
) -> Div {
    let coral = SlidePalette::Coral.ink();
    let img_side = (height * 0.34).clamp(112., 158.);
    let top_genre = report
        .genres
        .as_ref()
        .and_then(|g| g.top.first())
        .map(|g| g.name.clone())
        .unwrap_or_else(|| "Tu música".into());

    poster_frame(width, height, field_bg).child(
        div()
            .relative()
            .size_full()
            .p(px(14.))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .pt(px(2.))
                    .child(art(hero, px(img_side), px(img_side), px(6.))),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(10.))
                    .text_left()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgba(0xfaf9f6aa))
                                    .child("Top artistas"),
                            )
                            .children(report.top_artists.iter().take(5).enumerate().map(
                                |(i, artist)| {
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(coral)
                                        .truncate()
                                        .child(format!("{} {}", i + 1, artist.item.name))
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgba(0xfaf9f6aa))
                                    .child("Top canciones"),
                            )
                            .children(report.top_tracks.iter().take(5).enumerate().map(
                                |(i, track)| {
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(coral)
                                        .truncate()
                                        .child(format!("{} {}", i + 1, track.item.title))
                                },
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(10.))
                    .text_left()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgba(0xfaf9f6aa))
                                    .child("Minutos escuchados"),
                            )
                            .child(
                                div()
                                    .font_family(TypeRole::Display.family())
                                    .text_size(px(19.))
                                    .line_height(px(22.))
                                    .text_color(coral)
                                    .child(grouped(report.totals.minutes())),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgba(0xfaf9f6aa))
                                    .child("Top género"),
                            )
                            .child(
                                div()
                                    .font_family(TypeRole::Display.family())
                                    .text_size(px(16.))
                                    .line_height(px(20.))
                                    .text_color(coral)
                                    .truncate()
                                    .child(top_genre),
                            ),
                    ),
            )
            .child(poster_footer(report.period.year(), SlidePalette::Coral.hex())),
    )
}

/// Card 1: "Tus momentos destacados" (video 05:04).
fn summary_card_highlights(
    report: &WrappedReport,
    covers: &[Option<Arc<Image>>],
    field_bg: Option<Arc<RenderImage>>,
    width: f32,
    height: f32,
) -> Div {
    let lav = SlidePalette::Lavender.ink();
    let top_artist = report
        .top_artists
        .first()
        .map(|a| (a.item.name.clone(), format!("{} minutos", grouped((a.listened_seconds / 60).max(1)))))
        .unwrap_or_else(|| ("—".into(), String::new()));
    let top_song = report
        .top_tracks
        .first()
        .map(|s| (s.item.title.clone(), format!("{} reproducciones", grouped(s.plays))))
        .unwrap_or_else(|| ("—".into(), String::new()));
    let top_album = report
        .top_albums
        .first()
        .map(|a| (a.item.title.clone(), format!("{} minutos", grouped((a.listened_seconds / 60).max(1)))))
        .unwrap_or_else(|| ("—".into(), String::new()));
    let streak = (
        format!("{} días", report.highlights.streak_days),
        format!("{} canciones distintas", grouped(report.totals.distinct_tracks.into())),
    );

    let cluster_h = (height * 0.36).clamp(116., 162.);
    let thumb = (width * 0.29).clamp(68., 96.);
    let offsets = [
        (width * 0.16, 4.),
        (width * 0.48, 8.),
        (width * 0.30, cluster_h * 0.34),
    ];
    let cluster = div().relative().w_full().h(px(cluster_h)).children(
        offsets.into_iter().enumerate().map(|(i, (x, y))| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .shadow_lg()
                .child(art(covers.get(i).cloned().flatten(), px(thumb), px(thumb), px(4.)))
        }),
    );

    let cell = |label: &'static str, (main, sub): (String, String)| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .text_left()
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(rgba(0xfaf9f6aa))
                    .child(label),
            )
            .child(
                div()
                    .font_family(TypeRole::Display.family())
                    .text_size(px(15.))
                    .line_height(px(18.))
                    .text_color(lav)
                    .line_clamp(2)
                    .child(main),
            )
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(rgba(0xfaf9f6b8))
                    .truncate()
                    .child(sub),
            )
    };

    poster_frame(width, height, field_bg).child(
        div()
            .relative()
            .size_full()
            .p(px(14.))
            .flex()
            .flex_col()
            .justify_between()
            .child(cluster)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(10.))
                            .child(cell("Top artista", top_artist))
                            .child(cell("Top canción", top_song)),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(10.))
                            .child(cell("Top álbum", top_album))
                            .child(cell("Mejor racha", streak)),
                    ),
            )
            .child(poster_footer(
                report.period.year(),
                SlidePalette::Lavender.hex(),
            )),
    )
}

/// Card 2: "Tu yo musical" (video 05:05).
fn summary_card_identity(
    report: &WrappedReport,
    hero: Option<Arc<Image>>,
    field_bg: Option<Arc<RenderImage>>,
    width: f32,
    height: f32,
) -> Div {
    let lime = SlidePalette::Lime.ink();
    let dia = (height * 0.34).clamp(112., 154.);
    let age_text = report
        .listening_age
        .map(|a| a.years.to_string())
        .unwrap_or_else(|| format!("{}", report.totals.distinct_artists));
    let age_label = if report.listening_age.is_some() {
        "Edad musical"
    } else {
        "Artistas escuchados"
    };
    let genre_text = report
        .genres
        .as_ref()
        .and_then(|g| g.top.first())
        .map(|g| g.name.clone())
        .unwrap_or_else(|| format!("{} géneros", report.genres.as_ref().map_or(0, |g| g.distinct)));
    let place_text = report
        .music_place
        .as_ref()
        .map(|p| format!("{}, {}", p.city, p.country))
        .or_else(|| report.first_play.as_ref().map(|f| f.track.title.clone()))
        .unwrap_or_else(|| hours_phrase(report.totals.minutes()));
    let place_label = if report.music_place.is_some() {
        "Tu lugar musical"
    } else {
        "Primera canción"
    };

    poster_frame(width, height, field_bg).child(
        div()
            .relative()
            .size_full()
            .p(px(14.))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .pt(px(6.))
                    .child(
                        div()
                            .p(px(4.))
                            .rounded_full()
                            .border_2()
                            .border_color(rgba(0xc5f06d99))
                            .shadow_lg()
                            .child(art(hero, px(dia), px(dia), px(dia * 0.5))),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .text_left()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(10.))
                                            .text_color(rgba(0xfaf9f6aa))
                                            .child(age_label),
                                    )
                                    .child(
                                        div()
                                            .font_family(TypeRole::Display.family())
                                            .text_size(px(22.))
                                            .line_height(px(24.))
                                            .text_color(lime)
                                            .child(age_text),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(10.))
                                            .text_color(rgba(0xfaf9f6aa))
                                            .child("Top género"),
                                    )
                                    .child(
                                        div()
                                            .font_family(TypeRole::Display.family())
                                            .text_size(px(16.))
                                            .line_height(px(20.))
                                            .text_color(lime)
                                            .line_clamp(2)
                                            .child(genre_text),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgba(0xfaf9f6aa))
                                    .child(place_label),
                            )
                            .child(
                                div()
                                    .font_family(TypeRole::Display.family())
                                    .text_size(px(18.))
                                    .line_height(px(22.))
                                    .text_color(lime)
                                    .line_clamp(2)
                                    .child(place_text),
                            ),
                    ),
            )
            .child(poster_footer(report.period.year(), SlidePalette::Lime.hex())),
    )
}
