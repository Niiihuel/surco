//! Closing & atmospheric Wrapped slides:
//! - Bonus / Time Machine highlight card
//! - FinaleTease ("2026" -> "Uf, qué año")
//! - Summary 3-card ShareCard Poster Carousel ported 1:1 (`293.4×521.3`, 171.3 photo,
//!   columns at 7.5% & 52.4%, 13.3 pt rows every 15.67 pt, 22 pt totals, 8 pt dots)

use std::sync::Arc;

use gpui_kit::{prelude::*, *};
use surco_engine::wrapped::WrappedReport;

use crate::icons::bundled_glyph;

use super::cards::{drag_surface, DragSurface};
use super::super::{
    fx::demo_art::{self, CoverArt},
    motion::{self, phase},
    slides::{grouped, hours_phrase},
    story::{art, WrappedStory},
    tokens::{SlidePalette, TypeRole, SURFACE, WHITE},
};

const SHARE_REF_W: f32 = 293.4;
const SHARE_REF_H: f32 = 521.3;

/// RadialWarp highlight slide: streak + most-repeated song + year pill.
pub(in crate::ui::modals::wrapped) fn bonus_slide(
    report: &WrappedReport,
    highlight_cover: Option<CoverArt>,
    t: f32,
    width: Pixels,
) -> Div {
    let ink = SlidePalette::Lavender.ink();
    let title_in = phase(t, motion::TITLE);
    let card_in = phase(t, (0.45, 0.45));
    let detail_in = phase(t, motion::DETAIL);
    let year = report.period.year();
    let side = (f32::from(width) * 0.50).clamp(136., 190.);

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
                .p(px(3.))
                .border_1()
                .border_color(rgba(0x8e95f766))
                .bg(rgba(0x161620cc))
                .shadow_lg()
                .child(art(highlight_cover, px(side), px(side), px(0.))),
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

/// FinaleTease: glowing "2026" emblem fading into "Uf, qué año" + "Ahora disfrutá de tus logros."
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
                            .text_size(px(22.))
                            .line_height(px(26.))
                            .text_color(ink)
                            .child("Uf, qué año"),
                    ),
            )
            .child(
                TypeRole::Body
                    .apply(div(), width)
                    .text_size(px(14.5))
                    .text_color(ink)
                    .opacity(sub_in)
                    .child("Ahora disfrutá de tus logros."),
            )
    }
}

/// Summary 3-card ShareCard Poster Carousel ported 1:1 from `ShareCard/README.md` & `bundle.css:311-321`:
/// Exact `293.4 × 521.3` poster aspect, `flex_shrink_0` layout strictly bounded by `avail_height`
/// so `"Tu año musical"` NEVER overlaps the poster, and `8 pt` pagination dots below.
#[allow(clippy::too_many_arguments)]
pub(in crate::ui::modals::wrapped) fn summary_carousel(
    report: &WrappedReport,
    hero_cover: Option<CoverArt>,
    highlight_covers: &[Option<CoverArt>],
    field_bg: Option<Arc<RenderImage>>,
    page: usize,
    offset: (f32, Pixels),
    t: f32,
    width: Pixels,
    avail_height: Pixels,
    cx: &mut Context<WrappedStory>,
) -> Div {
    let page = page.min(2);
    let titles = ["Tu año musical", "Tus momentos destacados", "Tu yo musical"];
    let title_in = phase(t, motion::TITLE);

    // Reserve guaranteed space for title (28 px), dots (24 px), hint (18 px), and 3 gaps (28 px).
    let max_h = (f32::from(avail_height) - 98.0).max(240.0);
    let max_w = f32::from(width) * 0.88;
    let s = (max_w / SHARE_REF_W).min(max_h / SHARE_REF_H).clamp(0.54, 1.0);

    let accent = match page {
        0 => SlidePalette::Coral.ink(),
        1 => SlidePalette::Lavender.ink(),
        _ => SlidePalette::Lime.ink(),
    };

    let poster_w = px(SHARE_REF_W * s);
    let (pages_offset, mut drag_offset) = offset;
    if pages_offset == 0. && ((page == 0 && drag_offset > px(0.))
        || (page == 2 && drag_offset < px(0.)))
    {
        drag_offset *= 0.28;
    }
    let posters = div()
        .id("wrapped-summary-posters")
        .relative()
        .w_full()
        .h(px(SHARE_REF_H * s))
        .flex_shrink_0()
        .overflow_hidden()
        .cursor_grab()
        .children((0..3).filter_map(|index| {
            let x = width * (index as f32 - page as f32 + pages_offset) + drag_offset;
            if x.abs() >= (width + poster_w) * 0.5 {
                return None;
            }
            let poster = match index {
                0 => share_card_year(report, hero_cover.clone(), field_bg.clone(), s),
                1 => share_card_highlights(report, highlight_covers, field_bg.clone(), s),
                _ => share_card_identity(report, hero_cover.clone(), field_bg.clone(), s),
            };
            Some(
                div().absolute().left(relative(0.5)).top_0()
                    .ml(x - poster_w * 0.5)
                    .child(poster),
            )
        }));

    // Exact 8 pt pagination dots (`tokens.json`: `size-dot = 8px`, `gap = 9.5px`).
    let dots = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .pt(px(2.))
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
        .child(div().flex().items_center().gap(px(9.5)).children(
            (0..3).map(|dot| {
                let active = dot == page;
                div()
                    .id(("wrapped-summary-dot", dot))
                    .cursor_pointer()
                    .size(px(8.))
                    .rounded_full()
                    .bg(rgba(if active { 0xffffffff } else { 0xffffff4d }))
                    .on_click(cx.listener(move |story, event: &ClickEvent, _, cx| {
                        if event.standard_click() {
                            story.set_summary_page(dot, px(0.), cx);
                        }
                        cx.stop_propagation();
                    }))
            }),
        ))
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
        .gap(px(10.))
        .child(
            div()
                .flex_shrink_0()
                .relative()
                .top(px(10. * (1. - title_in)))
                .opacity(title_in)
                .child(
                    TypeRole::Headline
                        .apply(div(), width)
                        .text_size(px(20.5))
                        .line_height(px(24.))
                        .text_color(accent)
                        .child(titles[page]),
                ),
        )
        .child(drag_surface(posters, DragSurface::Summary, cx))
        .child(dots)
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(12.))
                .text_color(rgba(0xfaf9f6a8))
                .child("Deslizá para ver más…"),
        )
}

/// ShareCard 9:16 poster frame (`293.4 × 521.3` scaled by `s`, square corners `radius-none = 0`).
fn poster_frame(s: f32, field_bg: Option<Arc<RenderImage>>, accent_tint: u32) -> Div {
    let w = SHARE_REF_W * s;
    let h = SHARE_REF_H * s;
    div()
        .relative()
        .flex_shrink_0()
        .w(px(w))
        .h(px(h))
        .overflow_hidden()
        .bg(SURFACE)
        .border_1()
        .border_color(rgba(0xffffff16))
        .shadow_lg()
        // Subtle field art bloom at top and bottom of the ShareCard (`ShareCard/README.md`).
        .children(field_bg.map(|image| {
            img(image)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .opacity(0.65)
        }))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(h * 0.42))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba((accent_tint << 8) | 0x44), 0.),
                    linear_color_stop(rgba(0x1c1c1c00), 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .top(px(h * 0.40))
                .left_0()
                .right_0()
                .bottom_0()
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x1c1c1cd8), 0.),
                    linear_color_stop(rgba(0x1c1c1cf2), 1.),
                )),
        )
}

fn poster_footer(year: u16, accent: u32, s: f32) -> Div {
    let w = SHARE_REF_W * s;
    div()
        .absolute()
        .left(px(w * 0.075))
        .right(px(w * 0.075))
        .bottom(px(16.0 * s))
        .flex()
        .items_center()
        .justify_between()
        .child(bundled_glyph("brand-mark", (18.0 * s).clamp(13., 20.), accent))
        .child(
            div()
                .font_family(TypeRole::Display.family())
                .text_size(px((10.0 * s).clamp(8., 11.)))
                .line_height(px((12.0 * s).clamp(9., 13.)))
                .text_color(rgb(accent))
                .child(format!("SURCO WRAPPED {year}")),
        )
}

/// Card 0: Exact `ShareCard` 1:1 (`293.4 × 521.3`, 171.3 square photo at top 44,
/// columns at 7.5% and 52.4% at top 262, rows 13.3 pt every 15.67 pt, totals 22 pt at top 400).
fn share_card_year(
    report: &WrappedReport,
    hero: Option<CoverArt>,
    field_bg: Option<Arc<RenderImage>>,
    s: f32,
) -> Div {
    let coral = SlidePalette::Coral.ink();
    let w = SHARE_REF_W * s;
    let photo = 171.3 * s;
    let col1_x = w * 0.075;
    let col2_x = w * 0.524;
    let col1_w = w * (0.524 - 0.075 - 0.025);
    let col2_w = w * (1.0 - 0.524 - 0.04);
    let row_font = (13.3 * s).clamp(9.0, 14.0);
    let row_pitch = 15.67 * s;
    let big_font = (22.0 * s).clamp(14.0, 23.0);
    let big_lh = 26.0 * s;

    let top_genre = report
        .genres
        .as_ref()
        .and_then(|g| g.top.first())
        .map(|g| g.name.clone())
        .unwrap_or_else(|| "Tu música".into());

    poster_frame(s, field_bg, 0xa03936)
        // 171.3 × 171.3 centered square photo at top 44 pt (`radius-none = 0`).
        .child(
            div()
                .absolute()
                .left(px((w - photo) * 0.5))
                .top(px(44.0 * s))
                .shadow_lg()
                .child(art(hero, px(photo), px(photo), px(0.))),
        )
        // Left column at 7.5%, top 262: Top artistas (13.3 pt rows every 15.67 pt).
        .child(
            div()
                .absolute()
                .left(px(col1_x))
                .top(px(262.0 * s))
                .w(px(col1_w))
                .flex()
                .flex_col()
                .text_left()
                .child(
                    div()
                        .mb(px(6.0 * s))
                        .text_size(px(row_font))
                        .line_height(px(row_pitch))
                        .text_color(coral)
                        .child("Top artistas"),
                )
                .children(report.top_artists.iter().take(5).enumerate().map(|(i, artist)| {
                    div()
                        .h(px(row_pitch))
                        .text_size(px(row_font))
                        .line_height(px(row_pitch))
                        .font_weight(FontWeight::BOLD)
                        .text_color(coral)
                        .truncate()
                        .child(format!("{} {}", i + 1, artist.item.name))
                })),
        )
        // Right column at 52.4%, top 262: Top canciones (13.3 pt rows every 15.67 pt).
        .child(
            div()
                .absolute()
                .left(px(col2_x))
                .top(px(262.0 * s))
                .w(px(col2_w))
                .flex()
                .flex_col()
                .text_left()
                .child(
                    div()
                        .mb(px(6.0 * s))
                        .text_size(px(row_font))
                        .line_height(px(row_pitch))
                        .text_color(coral)
                        .child("Top canciones"),
                )
                .children(report.top_tracks.iter().take(5).enumerate().map(|(i, track)| {
                    div()
                        .h(px(row_pitch))
                        .text_size(px(row_font))
                        .line_height(px(row_pitch))
                        .font_weight(FontWeight::BOLD)
                        .text_color(coral)
                        .truncate()
                        .child(format!("{} {}", i + 1, track.item.title))
                })),
        )
        // Totals row at top 400: 22 pt Display values at 7.5% and 52.4%.
        .child(
            div()
                .absolute()
                .left(px(col1_x))
                .top(px(400.0 * s))
                .w(px(col1_w))
                .flex()
                .flex_col()
                .text_left()
                .child(
                    div()
                        .mb(px(4.0 * s))
                        .text_size(px(row_font))
                        .line_height(px(row_pitch))
                        .text_color(coral)
                        .child("Minutos escuchados"),
                )
                .child(
                    div()
                        .font_family(TypeRole::Display.family())
                        .text_size(px(big_font))
                        .line_height(px(big_lh))
                        .text_color(coral)
                        .whitespace_nowrap()
                        .child(grouped(report.totals.minutes())),
                ),
        )
        .child(
            div()
                .absolute()
                .left(px(col2_x))
                .top(px(400.0 * s))
                .w(px(col2_w))
                .flex()
                .flex_col()
                .text_left()
                .child(
                    div()
                        .mb(px(4.0 * s))
                        .text_size(px(row_font))
                        .line_height(px(row_pitch))
                        .text_color(coral)
                        .child("Top género"),
                )
                .child(
                    div()
                        .font_family(TypeRole::Display.family())
                        .text_size(px(big_font * 0.88))
                        .line_height(px(big_lh))
                        .text_color(coral)
                        .truncate()
                        .child(top_genre),
                ),
        )
        .child(poster_footer(report.period.year(), SlidePalette::Coral.hex(), s))
}

/// Card 1: "Tus momentos destacados" in the same `293.4 × 521.3` poster frame.
fn share_card_highlights(
    report: &WrappedReport,
    covers: &[Option<CoverArt>],
    field_bg: Option<Arc<RenderImage>>,
    s: f32,
) -> Div {
    let lav = SlidePalette::Lavender.ink();
    let w = SHARE_REF_W * s;
    let col1_x = w * 0.075;
    let col2_x = w * 0.524;
    let col1_w = w * 0.42;
    let col2_w = w * 0.43;
    let lbl_font = (12.0 * s).clamp(8.5, 13.0);
    let val_font = (16.5 * s).clamp(11.5, 18.0);
    let sub_font = (11.0 * s).clamp(8.5, 12.0);

    let top_artist = report
        .top_artists
        .first()
        .map(|a| {
            (
                a.item.name.clone(),
                format!("{} min", grouped((a.listened_seconds / 60).max(1))),
            )
        })
        .unwrap_or_else(|| ("—".into(), String::new()));
    let top_song = report
        .top_tracks
        .first()
        .map(|s| (s.item.title.clone(), format!("{} reprod.", grouped(s.plays))))
        .unwrap_or_else(|| ("—".into(), String::new()));
    let top_album = report
        .top_albums
        .first()
        .map(|a| {
            (
                a.item.title.clone(),
                format!("{} min", grouped((a.listened_seconds / 60).max(1))),
            )
        })
        .unwrap_or_else(|| ("—".into(), String::new()));
    let streak = (
        format!("{} días", report.highlights.streak_days),
        format!("{} canciones", grouped(report.totals.distinct_tracks.into())),
    );

    let thumb = 94.0 * s;
    let cell = |label: &'static str, (main, sub): (String, String)| {
        div()
            .flex()
            .flex_col()
            .gap(px(3. * s))
            .text_left()
            .child(
                div()
                    .text_size(px(lbl_font))
                    .text_color(rgba(0xfaf9f6aa))
                    .child(label),
            )
            .child(
                div()
                    .font_family(TypeRole::Display.family())
                    .text_size(px(val_font))
                    .line_height(px(val_font * 1.15))
                    .text_color(lav)
                    .line_clamp(2)
                    .child(main),
            )
            .child(
                div()
                    .text_size(px(sub_font))
                    .text_color(rgba(0xfaf9f6b8))
                    .truncate()
                    .child(sub),
            )
    };

    poster_frame(s, field_bg, 0x5138c7)
        .child(
            div()
                .absolute()
                .left(px(46. * s))
                .top(px(42. * s))
                .shadow_lg()
                .child(art(covers.first().cloned().flatten(), px(thumb), px(thumb), px(0.))),
        )
        .child(
            div()
                .absolute()
                .left(px(152. * s))
                .top(px(54. * s))
                .shadow_lg()
                .child(art(covers.get(1).cloned().flatten(), px(thumb), px(thumb), px(0.))),
        )
        .child(
            div()
                .absolute()
                .left(px(98. * s))
                .top(px(122. * s))
                .shadow_lg()
                .child(art(covers.get(2).cloned().flatten(), px(thumb), px(thumb), px(0.))),
        )
        .child(
            div()
                .absolute()
                .left(px(col1_x))
                .top(px(262.0 * s))
                .w(px(col1_w))
                .child(cell("Top artista", top_artist)),
        )
        .child(
            div()
                .absolute()
                .left(px(col2_x))
                .top(px(262.0 * s))
                .w(px(col2_w))
                .child(cell("Top canción", top_song)),
        )
        .child(
            div()
                .absolute()
                .left(px(col1_x))
                .top(px(372.0 * s))
                .w(px(col1_w))
                .child(cell("Top álbum", top_album)),
        )
        .child(
            div()
                .absolute()
                .left(px(col2_x))
                .top(px(372.0 * s))
                .w(px(col2_w))
                .child(cell("Mejor racha", streak)),
        )
        .child(poster_footer(report.period.year(), SlidePalette::Lavender.hex(), s))
}

/// Card 2: "Tu yo musical" in the same `293.4 × 521.3` poster frame with chromatic ringed avatar.
fn share_card_identity(
    report: &WrappedReport,
    hero: Option<CoverArt>,
    field_bg: Option<Arc<RenderImage>>,
    s: f32,
) -> Div {
    let lime = SlidePalette::Lime.ink();
    let w = SHARE_REF_W * s;
    let col1_x = w * 0.075;
    let col2_x = w * 0.524;
    let col1_w = w * 0.42;
    let col2_w = w * 0.43;
    let dia = 160.0 * s;
    let ring_pad = 12.0 * s;
    let lbl_font = (13.0 * s).clamp(9.0, 14.0);
    let big_font = (22.0 * s).clamp(14.0, 23.0);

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
    let first_song = report
        .first_play
        .as_ref()
        .map(|first| first.track.title.clone())
        .unwrap_or_else(|| hours_phrase(report.totals.minutes()));

    poster_frame(s, field_bg, 0x4e792a)
        .child(
            div()
                .absolute()
                .left(px((w - (dia + ring_pad * 2.)) * 0.5))
                .top(px(36.0 * s))
                .size(px(dia + ring_pad * 2.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    img(demo_art::chromatic_ring())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                )
                .child(art(hero, px(dia), px(dia), px(dia * 0.5))),
        )
        .child(
            div()
                .absolute()
                .left(px(col1_x))
                .top(px(262.0 * s))
                .w(px(col1_w))
                .text_left()
                .child(
                    div()
                        .text_size(px(lbl_font))
                        .text_color(rgba(0xfaf9f6aa))
                        .child(age_label),
                )
                .child(
                    div()
                        .font_family(TypeRole::Display.family())
                        .text_size(px(big_font))
                        .line_height(px(big_font * 1.15))
                        .text_color(lime)
                        .child(age_text),
                ),
        )
        .child(
            div()
                .absolute()
                .left(px(col2_x))
                .top(px(262.0 * s))
                .w(px(col2_w))
                .text_left()
                .child(
                    div()
                        .text_size(px(lbl_font))
                        .text_color(rgba(0xfaf9f6aa))
                        .child("Top género"),
                )
                .child(
                    div()
                        .font_family(TypeRole::Display.family())
                        .text_size(px(big_font * 0.82))
                        .line_height(px(big_font * 1.05))
                        .text_color(lime)
                        .line_clamp(2)
                        .child(genre_text),
                ),
        )
        .child(
            div()
                .absolute()
                .left(px(col1_x))
                .top(px(366.0 * s))
                .w(px(w * 0.85))
                .text_left()
                .child(
                    div()
                        .text_size(px(lbl_font))
                        .text_color(rgba(0xfaf9f6aa))
                        .child("Primera canción"),
                )
                .child(
                    div()
                        .font_family(TypeRole::Display.family())
                        .text_size(px(big_font * 0.88))
                        .line_height(px(big_font * 1.12))
                        .text_color(lime)
                        .line_clamp(2)
                        .child(first_song),
                ),
        )
        .child(poster_footer(report.period.year(), SlidePalette::Lime.hex(), s))
}
