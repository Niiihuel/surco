//! Native phone layouts for Surco Replay.
#![forbid(unsafe_code)]

mod field;
mod media;
pub(super) mod motion;
mod poster;
mod slides;
mod story;

use chrono::{Datelike, Local};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        Sizable,
    },
    prelude::*,
    *,
};
use surco_engine::{
    replay::{self, Period, Summary},
    UiAction,
};

use crate::{
    host::SurcoApp,
    icons::glyph,
    theme::{self, encore, ACCENT, CONTROL_RADIUS, PANEL_RADIUS, UI_FONT},
    ui::text,
};

use super::{i18n, localization_args, localized, Cx};

pub(super) use story::render as story;

const BG: u32 = theme::BG_CANVAS;
const PANEL: u32 = theme::BG_ELEVATED;
const PAPER: u32 = theme::TEXT_PRIMARY;
const MUTED: u32 = theme::TEXT_SECONDARY;
const BLUE: u32 = 0xacc5ff;
const MINT: u32 = 0x8ce1bd;
const GOLD: u32 = 0xffcd80;

pub(super) fn period_label(period: Period) -> SharedString {
    match period {
        Period::PastYear(year) => year.to_string().into(),
        _ => text(&format!("common-replay-{}", period.slug())).into(),
    }
}

fn click(app: &mut SurcoApp, id: impl Into<String>, cx: &mut Cx<'_>) {
    app.dispatch(UiAction::Clicked { id: id.into() }, cx);
}

fn action(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    primary: bool,
    cx: &mut Cx<'_>,
) -> Div {
    let id = id.into();
    let label = label.into();
    let button = if primary {
        crate::ui::primary_button(id, label, cx)
    } else {
        crate::ui::button(id, label, cx).outline().px_4()
    };
    touch_control(button)
}

fn touch_control(button: Button) -> Div {
    div()
        .flex()
        .items_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            button
                .h(px(encore::CONTROL_BASE))
                .rounded_full()
                .font_family(UI_FONT),
        )
}

fn chip(
    id: impl Into<SharedString>,
    action_id: String,
    label: SharedString,
    icon: Option<&'static str>,
    selected: bool,
    cx: &mut Cx<'_>,
) -> Button {
    let fg = if selected { BG } else { PAPER };
    let fill = if selected {
        rgb(PAPER)
    } else {
        rgba(encore::BACKGROUND_TINTED_BASE)
    };
    Button::new(id.into())
        .text()
        .h(px(encore::CONTROL_BASE))
        .px_0()
        .flex_shrink_0()
        .accessibility_label(label.clone())
        .child(
            div()
                .h(px(encore::CONTROL_SM))
                .px_3()
                .rounded_full()
                .flex()
                .items_center()
                .gap_1p5()
                .bg(fill)
                .text_color(rgb(fg))
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .children(icon.map(|name| glyph(name, 14., fg)))
                .child(label),
        )
        .on_click(cx.listener(move |app, _, _, cx| click(app, action_id.clone(), cx)))
}

fn section_heading(label: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(24.))
        .line_height(px(29.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(PAPER))
        .child(label.into())
}

fn title(label: impl Into<SharedString>, font_size: f32) -> Div {
    div()
        .font_family("Dela Gothic One")
        .text_size(px(font_size))
        .line_height(px(font_size * 1.18))
        .text_color(rgb(PAPER))
        .child(label.into())
}

pub(in crate::ui) fn entry(cx: &mut Cx<'_>) -> Button {
    chip(
        "home-replay-mobile",
        "replay-open-story".into(),
        text("mobile-replay-chip").into(),
        Some("replay"),
        false,
        cx,
    )
}

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let state = &app.bridge.state;
    let period = state.replay_period;
    let now = Local::now();
    let year = now.year();
    let years = replay::past_years(&state.collection.plays, now);
    let summary = state.replay();
    let tint = match period {
        Period::Month => MINT,
        Period::All => GOLD,
        Period::Year => BLUE,
        Period::PastYear(year) => [BLUE, MINT, GOLD][year.rem_euclid(3) as usize],
    };
    let header = div()
        .flex()
        .items_center()
        .gap_3()
        .child(crate::icons::icon_btn(
            "back",
            "chevron-left",
            text("common-replay-back"),
            20.,
            encore::CONTROL_BASE,
            true,
            false,
            cx,
        ))
        .child(section_heading(text("common-replay")));
    let filters = div()
        .id("mobile-replay-periods")
        .flex()
        .gap_2()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .pb_1()
        .children(
            [Period::Year, Period::Month, Period::All]
                .into_iter()
                .chain(years.into_iter().map(Period::PastYear))
                .map(|choice| {
                    let label = if choice == Period::Year {
                        year.to_string().into()
                    } else {
                        period_label(choice)
                    };
                    let id = format!("replay-period:{}", choice.slug());
                    chip(id.clone(), id, label, None, choice == period, cx)
                }),
        );

    let motion_enabled =
        state.motion && !state.settings.reduce_motion && state.replay_story.is_none();
    let hero_field = match period {
        Period::Month => field::Field::Waves,
        Period::All => field::Field::Fan,
        _ => field::Field::Arcs,
    };
    let hero = div()
        .relative()
        .overflow_hidden()
        .rounded(px(18.))
        .bg(rgb(BG))
        .flex()
        .flex_col()
        .gap_3()
        .px_5()
        .py_6()
        .child(field::view(
            "replay-cover-field",
            hero_field,
            motion_enabled,
            window,
            cx,
        ))
        .child(title(period_label(period), 32.))
        .child(
            div()
                .text_sm()
                .text_color(rgb(MUTED))
                .child(if summary.plays > 0 {
                    text("mobile-replay-local")
                } else {
                    text("mobile-replay-empty-detail")
                }),
        )
        .when(summary.plays > 0, |d| {
            d.child(action(
                "replay-story",
                text("common-replay-story"),
                true,
                cx,
            ))
        })
        .when(summary.plays == 0, |d| {
            d.child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tint))
                    .child(text("common-replay-empty")),
            )
        });

    let hero = if motion_enabled {
        hero.with_animation(
            SharedString::from(format!("replay-year-{}", period.slug())),
            Animation::new(std::time::Duration::from_secs_f32(motion::YEAR)),
            |card, t| card.opacity(0.60 + 0.40 * motion::enter(motion::progress(t, 0.08, 0.5))),
        )
        .into_any_element()
    } else {
        hero.into_any_element()
    };
    div()
        .w_full()
        .max_w(px(520.))
        .mx_auto()
        .pt_3()
        .flex()
        .flex_col()
        .gap_4()
        .child(header)
        .child(filters)
        .child(hero)
        .child(super::wrapped::demo_entry(app, cx))
}

fn listening_time(seconds: u64) -> String {
    if seconds < 60 {
        localized!("mobile-replay-seconds", count = seconds)
    } else {
        quantity(
            seconds / 60,
            localized!("common-replay-minutes", count = seconds / 60),
        )
    }
}

fn quantity(number: u64, label: String) -> String {
    format!("{} {label}", super::replay::grouped(number))
}
