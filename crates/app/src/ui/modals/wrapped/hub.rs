use chrono::{Datelike, Local};
use gpui_kit::{
    component::button::{Button, ButtonCustomVariant, ButtonVariants},
    prelude::*,
    *,
};
use surco_engine::{
    replay::{self, Period},
    UiAction,
};

use crate::{
    host::SurcoApp,
    icons::{bundled_glyph, icon_btn},
    ui::text,
};

use super::super::{i18n, localization_args, localized, Cx};
use super::{
    fx::{card_art::card_art, hub_art::HubArt},
    open_year,
    slides::Slide,
    tokens::{TypeRole, WHITE},
};

const LIME: u32 = 0xc9f56c;
const LILAC: u32 = 0xa9a0ff;
const CORAL: u32 = 0xf99498;

const CHAPTERS: [(Slide, &str, HubArt, u32); 9] = [
    (
        Slide::FirstSong,
        "wrapped-chapter-first",
        HubArt::Cover,
        LILAC,
    ),
    (
        Slide::Minutes,
        "wrapped-chapter-minutes",
        HubArt::Lime,
        LIME,
    ),
    (
        Slide::ListeningAge,
        "wrapped-chapter-age",
        HubArt::Lavender,
        LILAC,
    ),
    (
        Slide::TopGenres,
        "wrapped-chapter-genres",
        HubArt::Coral,
        CORAL,
    ),
    (
        Slide::TopTracks,
        "wrapped-chapter-tracks",
        HubArt::Coral,
        CORAL,
    ),
    (
        Slide::TopAlbums,
        "wrapped-chapter-albums",
        HubArt::Lavender,
        LILAC,
    ),
    (
        Slide::ArtistsTease,
        "wrapped-chapter-artists",
        HubArt::Warp,
        LILAC,
    ),
    (
        Slide::Bonus,
        "wrapped-chapter-highlight",
        HubArt::Warp,
        LILAC,
    ),
    (
        Slide::Summary,
        "wrapped-chapter-summary",
        HubArt::Lime,
        LIME,
    ),
];

fn go_to_hub(app: &mut SurcoApp, cx: &mut Cx<'_>) {
    app.dispatch(
        UiAction::Clicked {
            id: "replay".into(),
        },
        cx,
    );
}

pub(in crate::ui) fn home_banner(motion: bool, cx: &mut Cx<'_>) -> Div {
    let phone = crate::ui::mobile_layout();
    let year = Local::now().year();
    let button = banner_button("home-wrapped-banner", cx)
        .h(px(32.))
        .px_4()
        .mt(px(14.))
        .font_weight(FontWeight::BOLD)
        .label(text("wrapped-lets-go"))
        .on_click(cx.listener(|app, _, window, cx| {
            // Stop here so the card's own click (open hub) does not also fire.
            cx.stop_propagation();
            open_year(app, None, window, cx)
        }));
    let card = div()
        .id("home-wrapped-card")
        .relative()
        .w_full()
        .min_h(px(if phone { 196. } else { 220. }))
        .rounded(px(12.))
        .overflow_hidden()
        .cursor_pointer()
        .bg(rgb(0x120f1c))
        .on_click(cx.listener(|app, _, _, cx| go_to_hub(app, cx)))
        .child(card_art(motion, px(12.)))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .text_center()
                .px(px(20.))
                .py(px(18.))
                .gap(px(6.))
                .child(
                    div()
                        .font_family(TypeRole::Headline.family())
                        .text_size(px(if phone { 24. } else { 30. }))
                        .line_height(px(if phone { 27.6 } else { 34.5 }))
                        .text_color(rgb(LILAC))
                        .child(localized!("wrapped-hub-title", year = year.to_string())),
                )
                .child(
                    div()
                        .max_w(px(420.))
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(rgba(0xd9d4ffcc))
                        .child(text("wrapped-hub-detail")),
                )
                .child(button),
        );
    div()
        .w_full()
        .p(px(1.5))
        .rounded(px(13.5))
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(LILAC), 0.),
            linear_color_stop(rgb(LIME), 1.),
        ))
        .child(card)
}

/// Quick-access tiles for the home's Wrapped filter: the Wrapped hub plus one tile per available chapter.
pub(in crate::ui) fn home_shortcuts(app: &mut SurcoApp, columns: usize, cx: &mut Cx<'_>) -> Div {
    let mut items: Vec<(Option<Slide>, &'static str, HubArt)> =
        vec![(None, "wrapped-name", HubArt::Cover)];
    if let Some(report) = app.bridge.state.wrapped_report() {
        let sequence = Slide::sequence(&report);
        items.extend(
            CHAPTERS
                .iter()
                .filter(|(slide, ..)| sequence.contains(slide))
                .map(|&(slide, label, art, _)| (Some(slide), label, art)),
        );
    }
    let columns = columns.max(1);
    let mut grid = div().flex().flex_col().gap_2();
    for (row_index, row) in items.chunks(columns).enumerate() {
        let mut line = div().w_full().flex().gap_2();
        for (col, &(slide, label, art)) in row.iter().enumerate() {
            line = line.child(shortcut_tile(
                row_index * columns + col,
                slide,
                label,
                art,
                cx,
            ));
        }
        for _ in row.len()..columns {
            line = line.child(div().flex_1());
        }
        grid = grid.child(line);
    }
    grid
}

fn shortcut_tile(
    index: usize,
    slide: Option<Slide>,
    label: &'static str,
    art: HubArt,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("wrapped-shortcut-{index}")))
        .flex_1()
        .min_w_0()
        .h(px(52.))
        .flex()
        .items_center()
        .gap(px(10.))
        .pr(px(10.))
        .rounded(px(4.))
        .overflow_hidden()
        .bg(rgba(0xffffff12))
        .hover(|s| s.bg(rgba(0xffffff1f)))
        .cursor_pointer()
        .child(
            img(art.image())
                .size(px(52.))
                .flex_shrink_0()
                .rounded_l(px(4.))
                .object_fit(ObjectFit::Cover),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(WHITE))
                .line_clamp(2)
                .child(text(label)),
        )
        .on_click(cx.listener(move |app, _, window, cx| match slide {
            Some(slide) => open_year(app, Some(slide), window, cx),
            None => go_to_hub(app, cx),
        }))
}

pub(in crate::ui::modals) fn render(app: &mut SurcoApp, cx: &mut Cx<'_>) -> Div {
    let phone = crate::ui::mobile_layout();
    let now = Local::now();
    let current_year = now.year();
    let year = match app.bridge.state.replay_period {
        Period::PastYear(year) => year,
        _ => current_year,
    };
    let years = replay::past_years(&app.bridge.state.collection.plays, now);
    let report = app.bridge.state.wrapped_report();
    let header = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(icon_btn(
            "back",
            "chevron-left",
            text("common-replay-back"),
            20.,
            40.,
            true,
            false,
            cx,
        ))
        .child(
            div()
                .id("wrapped-years")
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .children(
                    std::iter::once(current_year)
                        .chain(years)
                        .map(|choice| year_button(choice, current_year, year, cx)),
                ),
        );

    let hero = hero(year, report.is_none(), phone).when(report.is_some(), |banner| {
        banner.child(
            banner_button("wrapped-play-story", cx)
                .h(px(48.))
                .child(bundled_glyph("play", 15., 0x18151f))
                .child(text("wrapped-play-story"))
                .on_click(cx.listener(|app, _, window, cx| open_year(app, None, window, cx))),
        )
    });

    let mut page = div()
        .id("wrapped-hub")
        .w_full()
        .min_w_0()
        .max_w(px(1020.))
        .mx_auto()
        .py_4()
        .flex()
        .flex_col()
        .gap_5()
        .child(header)
        .child(hero);

    if let Some(report) = &report {
        let sequence = Slide::sequence(report);
        let chapters = CHAPTERS
            .iter()
            .copied()
            .filter(|(slide, ..)| sequence.contains(slide))
            .collect::<Vec<_>>();
        page = page.child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .font_family(TypeRole::Headline.family())
                        .text_size(px(if phone { 19. } else { 23. }))
                        .line_height(px(if phone { 25. } else { 30. }))
                        .text_color(rgb(WHITE))
                        .child(text("wrapped-chapters")),
                )
                .child(chapter_gallery(chapters, phone, cx)),
        );
    }
    div().w_full().min_w_0().child(page)
}

fn year_button(choice: i32, current: i32, selected: i32, cx: &mut Cx<'_>) -> Button {
    let slug = if choice == current {
        "year".into()
    } else {
        choice.to_string()
    };
    let action = format!("replay-period:{slug}");
    let button = Button::new(("wrapped-year", choice as usize))
        .rounded_full()
        .h(px(40.))
        .px_3()
        .flex_shrink_0()
        .label(choice.to_string())
        .toggled(choice == selected)
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }));
    if choice == selected {
        button.secondary()
    } else {
        button.outline()
    }
}

fn banner_button(id: &'static str, cx: &App) -> Button {
    Button::new(id)
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(rgb(0x18151f).into())
                .hover(rgb(0xe8f0dc).into())
                .active(rgb(0xcfd7c3).into()),
        )
        .bg(rgb(WHITE))
        .text_color(rgb(0x18151f))
        .rounded_full()
        .px_5()
}

fn hero(year: i32, empty: bool, phone: bool) -> Div {
    let size = if phone { 35. } else { 46. };
    div()
        .relative()
        .w_full()
        .min_h(px(if phone { 218. } else { 252. }))
        .rounded(px(18.))
        .overflow_hidden()
        .bg(rgb(0x201932))
        .px(px(if phone { 20. } else { 30. }))
        .py(px(23.))
        .flex()
        .flex_col()
        .justify_center()
        .when(phone, |d| d.items_center().text_center())
        .when(!phone, |d| d.items_start())
        .gap(px(12.))
        .child(backdrop(
            HubArt::Cover,
            18.,
            if phone { 0.80 } else { 0.92 },
        ))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(18.))
                .bg(linear_gradient(
                    if phone { 0. } else { 90. },
                    linear_color_stop(rgba(0x14101fec), 0.),
                    linear_color_stop(rgba(0x1a143c16), 1.),
                )),
        )
        .child(bundled_glyph("brand-mark", 24., LIME))
        .child(
            div()
                .font_family(TypeRole::Headline.family())
                .text_size(px(size))
                .line_height(px(size * 1.11))
                .text_color(rgb(LIME))
                .child(localized!("wrapped-hub-title", year = year.to_string())),
        )
        .child(
            div()
                .max_w(px(470.))
                .text_size(px(14.))
                .line_height(px(19.))
                .text_color(rgb(WHITE))
                .child(text(if empty {
                    "wrapped-empty-year"
                } else {
                    "wrapped-hub-detail"
                })),
        )
}

type Chapter = (Slide, &'static str, HubArt, u32);

fn chapter_gallery(chapters: Vec<Chapter>, phone: bool, cx: &mut Cx<'_>) -> AnyElement {
    if !phone {
        return div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap_3()
            .children(chapters.into_iter().map(|chapter| {
                chapter_card(chapter, 122., cx)
                    .flex_basis(px(168.))
                    .flex_1()
            }))
            .into_any_element();
    }
    let mut rail = div()
        .id("wrapped-chapter-rail")
        .w_full()
        .min_w_0()
        .flex()
        .gap_3()
        .overflow_x_scroll()
        .restrict_scroll_to_axis();
    let compact_cards = if let Some((first, rest)) = chapters.split_first() {
        rail = rail.child(chapter_card(*first, 244., cx).w(px(148.)).flex_shrink_0());
        rest
    } else {
        &[]
    };
    rail.children(compact_cards.chunks(2).map(|column| {
        div()
            .w(px(148.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_3()
            .children(
                column
                    .iter()
                    .map(|chapter| chapter_card(*chapter, 116., cx).w_full()),
            )
    }))
    .into_any_element()
}

fn chapter_card((slide, label, art, accent): Chapter, height: f32, cx: &mut Cx<'_>) -> Button {
    let label = text(label);
    Button::new(SharedString::from(format!("wrapped-chapter-{slide:?}")))
        .ghost()
        .relative()
        .h(px(height))
        .min_w(px(120.))
        .px_4()
        .rounded(px(12.))
        .overflow_hidden()
        .accessibility_label(label)
        .child(backdrop(art, 12., 0.76))
        .child(
            div()
                .w_full()
                .min_w_0()
                .whitespace_normal()
                .font_family(TypeRole::Headline.family())
                .text_center()
                .text_color(rgb(accent))
                .text_size(px(14.))
                .line_height(px(19.))
                .child(label),
        )
        .on_click(cx.listener(move |app, _, window, cx| open_year(app, Some(slide), window, cx)))
}

fn backdrop(art: HubArt, radius: f32, opacity: f32) -> Img {
    img(art.image())
        .absolute()
        .inset_0()
        .size_full()
        .rounded(px(radius))
        .object_fit(ObjectFit::Fill)
        .opacity(opacity)
}
