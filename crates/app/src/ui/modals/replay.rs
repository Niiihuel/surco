//! Spotify Wrapped / Replay editorial experience: vivid flat-color poster cards,
//! Dela Gothic One giant figures, interactive Top Artist deck, GPU-rendered multi-series
//! stacked `AreaChart` for 24-hour listening stats, highlights bento, and Story viewer.

use gpui_kit::component::chart::AreaChart;
use surco_engine::replay::{self, Period, Step, Summary};

use crate::icons::glyph;
use super::*;

// Spotify Wrapped / Surco editorial poster palette (matching original wrapped.rs).
const COAL: u32 = 0x272727;
const CREAM: u32 = 0xEFEFEA;
const YELLOW: u32 = 0xDAB503;
const LAVENDER: u32 = 0x9691FF;
const RED: u32 = 0xFF4834;
const GREEN: u32 = 0x95C90D;

const CHART_COLORS: [u32; 4] = [LAVENDER, RED, YELLOW, GREEN];

#[derive(Clone)]
struct HourPoint {
    label: SharedString,
    s0: f64,
    s1: f64,
    s2: f64,
    s3: f64,
    raw: [u64; 4],
}

pub(super) fn render(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let period = app.bridge.state.replay_period;
    let summary = app.bridge.state.replay();

    let phone = crate::ui::mobile_layout();
    let header = div()
        .w_full()
        .flex()
        .when(phone, |d| d.items_center())
        .when(!phone, |d| d.items_end())
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .when(phone, |d| d.flex_1().min_w_0())
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .when(phone, |d| d.text_size(px(34.)).line_height(px(40.)).font_weight(FontWeight::BOLD))
                        .when(!phone, |d| d.text_size(px(48.)).line_height(px(54.)))
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(text("common-replay")),
                )
                .child(detail(text("desktop-profile-only-you"))),
        )
        .when(summary.plays > 0, |d| {
            d.child(
                div()
                    .id("replay-story")
                    .when(phone, |d| d.flex_shrink_0())
                    .px_5()
                    .py_2p5()
                    .rounded_full()
                    .bg(rgb(ACCENT))
                    .hover(|s| s.bg(rgb(ACCENT_HOVER)))
                    .shadow_lg()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(BG_CANVAS))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "replay-story".into() }, cx);
                    }))
                    .child(glyph("replay", 16., BG_CANVAS))
                    .child(text("common-replay-story")),
            )
        });

    let periods = div()
        .id("replay-periods")
        .flex()
        .items_center()
        .gap_2()
        .when(!phone, |d| d.flex_wrap())
        .when(phone, |d| d.w_full().overflow_x_scroll().restrict_scroll_to_axis())
        .children(Period::ALL.into_iter().map(|choice| {
        let selected = choice == period;
        let id = format!("replay-period:{}", choice.slug());
        let action = id.clone();
        div()
            .id(SharedString::from(id))
            .when(phone, |d| d.flex_shrink_0())
            .px_4()
            .py_1p5()
            .rounded_full()
            .cursor_pointer()
            .text_xs()
            .font_weight(FontWeight::BOLD)
            .bg(if selected { rgb(TEXT_PRIMARY) } else { rgb(BG_CONTROL) })
            .text_color(if selected { rgb(BG_CANVAS) } else { rgb(TEXT_PRIMARY) })
            .hover(|s| s.bg(if selected { rgb(0xEAEAEA) } else { rgb(BG_HOVER) }))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
            }))
            .child(text(&format!("common-replay-{}", choice.slug())))
    }));

    let mut page = div()
        .w_full()
        .max_w(px(1160.))
        .mx_auto()
        .pb_10()
        .flex()
        .flex_col()
        .gap_5()
        .when(phone, |d| d.gap_3())
        .child(header)
        .child(periods);

    if summary.plays == 0 {
        return page.child(
            poster(COAL)
                .items_center()
                .py_12()
                .child(glyph("replay", 42., LAVENDER))
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_2xl()
                        .text_color(rgb(CREAM))
                        .child(text("common-replay-empty")),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(text("common-replay-empty-detail")),
                ),
        );
    }

    // 1. Giant Minutes Listened editorial poster (fixes missing numbers!)
    page = page.child(minutes_poster(&summary));

    // 2. Paired Top Songs (COAL) & Top Artists (LAVENDER) posters
    page = page.children(card_row(vec![
        slot(songs_poster(&summary, false, app, cx)),
        slot(artists_poster(&summary, false, app, cx)),
    ]));

    // 3. Paired Top Artist #1 Spotlight Deck (YELLOW) & Shareable Summary Poster (COAL)
    if !summary.top_artists.is_empty() {
        page = page.children(card_row(vec![
            slot(top_artist_spotlight(&summary, app, cx)),
            slot(summary_poster(&summary, app)),
        ]));
    }

    // 4. Interactive GPU Stacked AreaChart for 24-hour listening patterns (CREAM poster)
    page = page.child(hours_graph_poster(&summary, period));

    // 5. Facts / Highlights Bento Row (Streak, Busiest Day, On Repeat)
    let fact_cards = facts_row(&summary, app);
    if !fact_cards.is_empty() {
        page = page.children(card_row(fact_cards));
    }

    page
}

pub(super) fn story(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let Some(story) = app.bridge.state.replay_story else {
        return column();
    };
    let period = app.bridge.state.replay_period;
    let summary = app.bridge.state.replay();
    let cards = summary.story();

    let progress_bars = div().w_full().flex().gap_1p5().children((0..cards.len()).map(|i| {
        div()
            .flex_1()
            .h(px(3.5))
            .rounded_full()
            .bg(if i <= story.step { rgb(TEXT_PRIMARY) } else { rgba(0xFFFFFF33) })
    }));

    let slide = match cards.get(story.step) {
        Some(Step::Intro) => poster(COAL)
            .items_center()
            .py_10()
            .child(block_badge(text("common-replay"), COAL, YELLOW))
            .child(
                div()
                    .font_family(DISPLAY_FONT)
                    .text_size(px(36.))
                    .text_color(rgb(CREAM))
                    .text_center()
                    .child(text("common-replay-intro")),
            )
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(LAVENDER))
                    .child(format!(
                        "{} {}",
                        grouped(summary.plays as u64),
                        localized!("common-replay-plays", count = summary.plays)
                    )),
            ),
        Some(Step::Minutes) => minutes_poster(&summary),
        Some(Step::TopArtist) => top_artist_spotlight(&summary, app, cx),
        Some(Step::Songs) => songs_poster(&summary, true, app, cx),
        Some(Step::Artists) => artists_poster(&summary, true, app, cx),
        Some(Step::Hours) => hours_graph_poster(&summary, period),
        Some(Step::Facts) => {
            let cards = facts_row(&summary, app);
            div().flex().flex_col().gap_3().children(cards)
        }
        Some(Step::Tops) => summary_poster(&summary, app),
        None => poster(COAL).child(detail(text("common-replay-empty"))),
    };

    column()
        .gap_3()
        .child(progress_bars)
        .child(
            row()
                .justify_between()
                .child(div().font_family(DISPLAY_FONT).text_lg().child(text("common-replay")))
                .child(button("story-close", text("common-close"), cx)),
        )
        .child(slide)
        .child(
            actions()
                .child(button("story-back", text("common-back"), cx).disabled(story.step == 0))
                .child(button(
                    "story-pause",
                    text(if story.paused.is_some() {
                        "common-replay-story-go-on"
                    } else {
                        "common-replay-story-hold"
                    }),
                    cx,
                ))
                .child(primary_button(
                    "story-next",
                    text(if story.step + 1 < cards.len() {
                        "desktop-next"
                    } else {
                        "common-close"
                    }),
                    cx,
                )),
        )
}

/// Desktop lays a group of cards out in one row; phones stack them as full-width cards.
fn card_row(cards: Vec<Div>) -> Vec<Div> {
    if crate::ui::mobile_layout() {
        cards
    } else {
        vec![div().w_full().flex().gap_4().children(cards)]
    }
}

/// A card's slot in `card_row`: an equal-width column on desktop, full width on phones.
fn slot(card: Div) -> Div {
    let slot = div().child(card);
    if crate::ui::mobile_layout() { slot.w_full() } else { slot.flex_1().min_w_0() }
}

fn poster(bg_hex: u32) -> Div {
    div()
        .relative()
        .w_full()
        .p_6()
        .rounded(px(12.))
        .overflow_hidden()
        .bg(rgb(bg_hex))
        .flex()
        .flex_col()
        .gap_4()
}

fn block_badge(label: impl Into<SharedString>, ink: u32, fill: u32) -> Div {
    div()
        .px_3p5()
        .py_1()
        .rounded(px(4.))
        .bg(rgb(fill))
        .font_family(DISPLAY_FONT)
        .text_base()
        .text_color(rgb(ink))
        .child(label.into())
}

fn minutes_poster(summary: &Summary) -> Div {
    let days = summary.minutes / (24 * 60);
    let equivalent = if days >= 1 {
        localized!("common-replay-minutes-days", count = days)
    } else if summary.minutes >= 60 {
        localized!("common-replay-minutes-hours", count = summary.minutes / 60)
    } else {
        String::new()
    };

    let stat_chip = |value: u64, unit: String| {
        div()
            .px_3p5()
            .py_1p5()
            .rounded_full()
            .bg(rgba(0xFFFFFF14))
            .flex()
            .items_center()
            .gap_1p5()
            .child(
                div()
                    .font_family(DISPLAY_FONT)
                    .text_sm()
                    .text_color(rgb(CREAM))
                    .child(grouped(value)),
            )
            .child(div().text_xs().text_color(rgba(0xEFEFEACC)).child(unit))
    };

    poster(COAL)
        .items_center()
        .py_8()
        // Decorative Wrapped corner ring accents
        .child(
            div()
                .absolute()
                .top(px(-90.))
                .right(px(-90.))
                .size(px(220.))
                .rounded_full()
                .border(px(14.))
                .border_color(rgba(0x9691FF55)),
        )
        .child(
            div()
                .absolute()
                .bottom(px(-80.))
                .left(px(-80.))
                .size(px(190.))
                .rounded_full()
                .border(px(12.))
                .border_color(rgba(0xEFEFEA28)),
        )
        .child(
            div()
                .font_family(DISPLAY_FONT)
                .text_lg()
                .text_color(rgb(CREAM))
                .child(text("common-replay-minutes-title")),
        )
        .child(
            div()
                .font_family(DISPLAY_FONT)
                .text_size(px(if crate::ui::mobile_layout() { 56. } else { 76. }))
                .line_height(px(if crate::ui::mobile_layout() { 62. } else { 82. }))
                .text_color(rgb(LAVENDER))
                .child(grouped(summary.minutes)),
        )
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(CREAM))
                .child(localized!("common-replay-minutes", count = summary.minutes)),
        )
        .when(!equivalent.is_empty(), |d| {
            d.child(div().text_sm().text_color(rgba(0xEFEFEACC)).child(equivalent))
        })
        .child(
            div()
                .pt_2()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap_2()
                .child(stat_chip(
                    summary.plays as u64,
                    localized!("common-replay-plays", count = summary.plays),
                ))
                .child(stat_chip(
                    summary.songs as u64,
                    localized!("common-replay-songs", count = summary.songs),
                ))
                .child(stat_chip(
                    summary.artists as u64,
                    localized!("common-replay-artists", count = summary.artists),
                )),
        )
}

fn songs_poster(summary: &Summary, in_story: bool, app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let max_min = summary.top_songs.first().map(|r| r.minutes.max(1)).unwrap_or(1) as f32;
    let mut card = poster(COAL).child(div().flex().child(block_badge(
        text("common-replay-top-songs"),
        COAL,
        CREAM,
    )));
    for (index, rank) in summary.top_songs.iter().take(5).enumerate() {
        let art = app.cover(rank.track.artwork_url.as_deref());
        let id = format!("{}:{index}", if in_story { "story-song" } else { "replay-song" });
        let share = (rank.minutes as f32 / max_min).clamp(0.08, 1.0);
        card = card.child(ranked_row(
            id,
            index,
            rank.track.title.clone(),
            format!(
                "{} · {}",
                rank.track.artist,
                localized!("common-replay-song-heard", plays = rank.plays, minutes = rank.minutes)
            ),
            art,
            false,
            CREAM,
            LAVENDER,
            share,
            cx,
        ));
    }
    card
}

fn artists_poster(summary: &Summary, in_story: bool, app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let max_min = summary.top_artists.first().map(|r| r.minutes.max(1)).unwrap_or(1) as f32;
    let mut card = poster(LAVENDER).child(div().flex().child(block_badge(
        text("common-replay-top-artists"),
        CREAM,
        COAL,
    )));
    for (index, rank) in summary.top_artists.iter().take(5).enumerate() {
        let art = app.cover(rank.track.artwork_url.as_deref());
        let id = format!("{}:{index}", if in_story { "story-artist" } else { "replay-artist" });
        let share = (rank.minutes as f32 / max_min).clamp(0.08, 1.0);
        card = card.child(ranked_row(
            id,
            index,
            rank.track.artist.clone(),
            localized!("common-replay-song-heard", plays = rank.plays, minutes = rank.minutes),
            art,
            true,
            COAL,
            COAL,
            share,
            cx,
        ));
    }
    card
}

#[allow(clippy::too_many_arguments)]
fn ranked_row(
    action_id: String,
    index: usize,
    title: String,
    subtitle: String,
    art: Option<std::sync::Arc<Image>>,
    round_art: bool,
    ink: u32,
    bar_color: u32,
    share: f32,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let phone = crate::ui::mobile_layout();
    let click_id = action_id.clone();
    let frame_box = div()
        .size(px(48.))
        .flex_shrink_0()
        .p(px(2.))
        .bg(rgb(CREAM))
        .when(round_art, |d| d.rounded_full())
        .when(!round_art, |d| d.rounded(px(4.)))
        .child(
            div()
                .size_full()
                .overflow_hidden()
                .when(round_art, |d| d.rounded_full())
                .when(!round_art, |d| d.rounded(px(2.)))
                .child(cover(art, px(44.))),
        );

    div()
        .id(SharedString::from(format!("wrapped-row:{action_id}")))
        .w_full()
        .p_2()
        .rounded(px(6.))
        .hover(|s| s.bg(rgba(0x00000018)))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_3()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: click_id.clone() }, cx);
        }))
        .child(
            div()
                .w(px(if phone { 32. } else { 36. }))
                .font_family(DISPLAY_FONT)
                .text_xl()
                .when(phone, |d| d.font_weight(FontWeight::BOLD).whitespace_nowrap().flex_shrink_0())
                .text_color(rgb(ink))
                .child(format!("{:02}", index + 1)),
        )
        .child(frame_box)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_sm()
                        .when(phone, |d| d.text_size(px(15.)))
                        .text_color(rgb(ink))
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_xs()
                        .when(phone, |d| d.text_size(px(13.)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(ink))
                        .opacity(0.8)
                        .truncate()
                        .child(subtitle),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgba(0x00000022))
                        .child(div().h_full().rounded_full().bg(rgb(bar_color)).w(relative(share))),
                ),
        )
}

fn top_artist_spotlight(summary: &Summary, app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let count = summary.top_artists.len().min(5);
    let idx = if count > 0 {
        (app.bridge.state.replay_deck(std::time::Instant::now()).floor() as usize) % count
    } else {
        0
    };
    let Some(artist) = summary.top_artists.get(idx) else {
        return poster(YELLOW);
    };
    let art = app.cover(artist.track.artwork_url.as_deref());
    let (ring, photo) = if crate::ui::mobile_layout() { (200., 192.) } else { (148., 140.) };
    poster(YELLOW)
        .items_center()
        .justify_between()
        .child(block_badge(
            localized!("common-replay-top-artist", rank = idx + 1),
            YELLOW,
            COAL,
        ))
        .child(
            div()
                .size(px(ring))
                .p(px(4.))
                .rounded_full()
                .bg(rgb(CREAM))
                .shadow_xl()
                .child(div().size_full().rounded_full().overflow_hidden().child(cover(art, px(photo)))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .font_family(DISPLAY_FONT)
                        .text_2xl()
                        .text_color(rgb(COAL))
                        .text_center()
                        .child(artist.track.artist.clone()),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COAL))
                        .child(localized!(
                            "common-replay-song-heard",
                            plays = artist.plays,
                            minutes = artist.minutes
                        )),
                ),
        )
        .when(count > 1, |d| {
            d.child(
                div()
                    .id("replay-deck")
                    .px_4()
                    .py_1p5()
                    .rounded_full()
                    .bg(rgb(COAL))
                    .hover(|s| s.bg(rgb(0x181818)))
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(CREAM))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: "replay-deck".into() }, cx);
                    }))
                    .child(text("common-replay-deal")),
            )
        })
}

fn summary_poster(summary: &Summary, app: &mut SurcoApp) -> Div {
    let top_art = summary
        .top_artists
        .first()
        .and_then(|a| app.cover(a.track.artwork_url.as_deref()));

    let mut left_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(rgb(LAVENDER)).child(text("common-replay-top-artists")));
    for (i, a) in summary.top_artists.iter().take(5).enumerate() {
        left_col = left_col.child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(CREAM))
                .truncate()
                .child(format!("{} {}", i + 1, a.track.artist)),
        );
    }

    let mut right_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(rgb(YELLOW)).child(text("common-replay-top-songs")));
    for (i, s) in summary.top_songs.iter().take(5).enumerate() {
        right_col = right_col.child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(CREAM))
                .truncate()
                .child(format!("{} {}", i + 1, s.track.title)),
        );
    }

    poster(COAL)
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .size(px(88.))
                        .p(px(3.))
                        .rounded(px(6.))
                        .bg(rgb(CREAM))
                        .child(cover(top_art, px(82.))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_family(DISPLAY_FONT)
                                .text_3xl()
                                .text_color(rgb(GREEN))
                                .child(grouped(summary.minutes)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(CREAM))
                                .child(localized!("common-replay-minutes", count = summary.minutes)),
                        ),
                ),
        )
        .child(div().w_full().flex().gap_4().child(left_col).child(right_col))
        .child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(rgba(0xEFEFEA22))
                .flex()
                .justify_between()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xEFEFEA88))
                .child("SURCO REPLAY")
                .child(format!(
                    "{} {}",
                    grouped(summary.plays as u64),
                    localized!("common-replay-plays", count = summary.plays)
                )),
        )
}

/// Interactive GPU-rendered multi-series stacked `AreaChart` on CREAM editorial poster!
fn hours_graph_poster(summary: &Summary, period: Period) -> Div {
    let mut series_names: Vec<String> = summary
        .hours_of
        .iter()
        .zip(&summary.top_artists)
        .take(3)
        .map(|(_, a)| a.track.artist.clone())
        .collect();

    let mut data = Vec::with_capacity(24);
    let mut has_rest = false;
    for h in 0..24 {
        let a0 = summary.hours_of.first().map_or(0, |a| a[h]);
        let a1 = summary.hours_of.get(1).map_or(0, |a| a[h]);
        let a2 = summary.hours_of.get(2).map_or(0, |a| a[h]);
        let rest = summary.hours[h].saturating_sub(a0 + a1 + a2);
        if rest > 0 {
            has_rest = true;
        }
        // Cumulative stacked Y coordinates so top artist bands layer cleanly.
        let s0 = a0 as f64;
        let s1 = s0 + a1 as f64;
        let s2 = s1 + a2 as f64;
        let s3 = s2 + rest as f64;
        data.push(HourPoint {
            label: format!("{h:02}:00").into(),
            s0,
            s1,
            s2,
            s3,
            raw: [a0, a1, a2, rest],
        });
    }
    if has_rest {
        series_names.push(text("common-replay-everyone-else").to_owned());
    }

    let mut chart = AreaChart::new(data)
        .id("replay-hours-area-chart")
        .appear(true)
        .appear_key(period.slug())
        .x(|p: &HourPoint| p.label.clone())
        .tick_margin(4)
        .grid(true)
        .tooltip_title(|p: &HourPoint| p.label.clone())
        .tooltip_value(|p: &HourPoint, idx, _| format!("{} min", p.raw.get(idx).copied().unwrap_or(0)).into());

    // Paint back-to-front (largest cumulative series first) so lower bands stay vivid on top!
    if has_rest {
        let c = rgb(CHART_COLORS[3]);
        chart = chart
            .y(|p: &HourPoint| p.s3)
            .stroke(c)
            .fill(linear_gradient(
                180.0,
                linear_color_stop(rgba(0x95C90DAA), 0.0),
                linear_color_stop(rgba(0x95C90D18), 1.0),
            ))
            .natural()
            .name(text("common-replay-everyone-else"));
    }
    if summary.hours_of.len() >= 3 {
        let c = rgb(CHART_COLORS[2]);
        chart = chart
            .y(|p: &HourPoint| p.s2)
            .stroke(c)
            .fill(linear_gradient(
                180.0,
                linear_color_stop(rgba(0xDAB503BB), 0.0),
                linear_color_stop(rgba(0xDAB50320), 1.0),
            ))
            .natural()
            .name(summary.top_artists[2].track.artist.clone());
    }
    if summary.hours_of.len() >= 2 {
        let c = rgb(CHART_COLORS[1]);
        chart = chart
            .y(|p: &HourPoint| p.s1)
            .stroke(c)
            .fill(linear_gradient(
                180.0,
                linear_color_stop(rgba(0xFF4834BB), 0.0),
                linear_color_stop(rgba(0xFF483420), 1.0),
            ))
            .natural()
            .name(summary.top_artists[1].track.artist.clone());
    }
    if !summary.hours_of.is_empty() {
        let c = rgb(CHART_COLORS[0]);
        chart = chart
            .y(|p: &HourPoint| p.s0)
            .stroke(c)
            .fill(linear_gradient(
                180.0,
                linear_color_stop(rgba(0x9691FFCC), 0.0),
                linear_color_stop(rgba(0x9691FF24), 1.0),
            ))
            .natural()
            .name(summary.top_artists[0].track.artist.clone());
    } else {
        chart = chart
            .y(|p: &HourPoint| p.s3)
            .stroke(rgb(LAVENDER))
            .fill(linear_gradient(
                180.0,
                linear_color_stop(rgba(0x9691FFCC), 0.0),
                linear_color_stop(rgba(0x9691FF24), 1.0),
            ))
            .natural()
            .name(text("common-replay-when"));
    }

    let legend = div().flex().flex_wrap().gap_4().children(
        series_names.into_iter().enumerate().map(|(i, name)| {
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .size(px(10.))
                        .rounded_full()
                        .bg(rgb(CHART_COLORS[i.min(3)])),
                )
                .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(rgb(COAL)).child(name))
        }),
    );

    poster(CREAM)
        .child(div().flex().child(block_badge(text("common-replay-when"), YELLOW, COAL)))
        .children(replay::part_of_day(&summary.hours).map(|part| {
            div().text_base().font_weight(FontWeight::MEDIUM).text_color(rgb(COAL)).child(text(part))
        }))
        .child(legend)
        .child(div().w_full().h(px(if crate::ui::mobile_layout() { 220. } else { 230. })).text_color(rgb(COAL)).child(chart))
}

fn facts_row(summary: &Summary, app: &mut SurcoApp) -> Vec<Div> {
    let mut cards = Vec::new();
    if summary.streak > 1 {
        cards.push(
            slot(
                poster(COAL)
                    .items_center()
                    .child(
                        div()
                            .font_family(DISPLAY_FONT)
                            .text_base()
                            .text_color(rgb(CREAM))
                            .child(text("common-replay-streak-title")),
                    )
                    .child(
                        div()
                            .font_family(DISPLAY_FONT)
                            .text_size(px(56.))
                            .text_color(rgb(YELLOW))
                            .child(summary.streak.to_string()),
                    )
                    .child(div().text_sm().text_color(rgb(CREAM)).child(text("common-replay-streak"))),
            ),
        );
    }
    if let Some((day, mins)) = summary.busiest_day {
        cards.push(
            slot(
                poster(CREAM)
                    .items_center()
                    .child(
                        div()
                            .font_family(DISPLAY_FONT)
                            .text_base()
                            .text_color(rgb(COAL))
                            .child(text("common-replay-busiest-title")),
                    )
                    .child(
                        div()
                            .font_family(DISPLAY_FONT)
                            .text_size(px(52.))
                            .text_color(rgb(RED))
                            .child(day.format("%d/%m").to_string()),
                    )
                    .child(
                        div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(COAL)).child(
                            localized!(
                                "common-replay-busiest-line",
                                minutes = mins,
                                year = day.format("%Y").to_string()
                            ),
                        ),
                    ),
            ),
        );
    }
    if let Some((track, times)) = &summary.on_repeat {
        let art = app.cover(track.artwork_url.as_deref());
        cards.push(
            slot(
                poster(LAVENDER)
                    .items_center()
                    .child(
                        div()
                            .font_family(DISPLAY_FONT)
                            .text_base()
                            .text_color(rgb(COAL))
                            .child(text("common-replay-on-repeat-title")),
                    )
                    .child(
                        div()
                            .size(px(86.))
                            .p(px(3.))
                            .rounded(px(6.))
                            .bg(rgb(COAL))
                            .child(cover(art, px(80.))),
                    )
                    .child(block_badge(track.title.clone(), CREAM, COAL))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(COAL))
                            .child(localized!("common-replay-on-repeat-line", times = *times)),
                    ),
            ),
        );
    }
    cards
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}
