//! The annual Wrapped story mounted from Replay.
#![forbid(unsafe_code)]

mod components;
pub(crate) mod drawer;
mod fx;
mod input;
mod motion;
mod slides;
mod story;
mod text_fit;
pub(crate) mod tokens;

pub(crate) use story::WrappedStory;

use crate::host::SurcoApp;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        Disableable,
    },
    prelude::*,
    *,
};

/// Opens the year of the listener's own history; with nothing heard this year it waits for music.
pub(super) fn demo_entry(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> Button {
    let heard = heard_this_year(&app.bridge.state.collection.plays);
    Button::new("wrapped-demo-entry")
        .secondary()
        .disabled(!heard)
        .label(crate::ui::text(if heard {
            "common-wrapped-demo"
        } else {
            "common-wrapped-empty"
        }))
        .rounded(tokens::PILL_RADIUS)
        .h(tokens::CONTROL)
        .on_click(cx.listener(|app, event: &ClickEvent, window, cx| {
            if !event.standard_click() || app.wrapped_story.is_some() {
                return;
            }
            app.dispatch(
                surco_engine::UiAction::Clicked {
                    id: "wrapped-open".into(),
                },
                cx,
            );
            let Some(report) = app.bridge.state.wrapped_report() else {
                return;
            };
            open(app, report, window, cx);
        }))
}

/// Mounts the story over the app; it comes back to what was playing when it closes.
fn open(
    app: &mut SurcoApp,
    report: surco_engine::wrapped::WrappedReport,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Entity<WrappedStory> {
    let return_focus = window.focused(cx).unwrap_or_else(|| app.root_focus.clone());
    let motion = app.bridge.state.motion && !app.bridge.state.settings.reduce_motion;
    let host = cx.weak_entity();
    let story = cx.new(|cx| WrappedStory::new(report, motion, host, return_focus, window, cx));
    cx.subscribe(&story, |app, _, _: &story::StoryClosed, cx| {
        app.wrapped_story = None;
        // What played before the story comes back as it was.
        app.dispatch(
            surco_engine::UiAction::Clicked {
                id: "wrapped-close".into(),
            },
            cx,
        );
        cx.notify();
    })
    .detach();
    app.wrapped_story = Some(story.clone());
    cx.notify();
    story
}

/// Debug builds only: `SURCO_WRAPPED_DEMO=1` (optionally `SURCO_WRAPPED_SLIDE=<Slide name>`), or a
/// `wrapped-demo` file in the data folder holding the slide name, opens the 2026 demo straight
/// away. The file is how the Android emulator asks for it (`adb shell run-as …`).
#[cfg(debug_assertions)]
pub(crate) fn open_demo(
    app: &mut SurcoApp,
    dir: &std::path::Path,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    let slide = match std::env::var("SURCO_WRAPPED_DEMO") {
        Ok(demo) if !demo.is_empty() => std::env::var("SURCO_WRAPPED_SLIDE").unwrap_or_default(),
        _ => match std::fs::read_to_string(dir.join("wrapped-demo")) {
            Ok(slide) => slide.trim().to_owned(),
            Err(_) => return,
        },
    };
    let story = open(
        app,
        surco_engine::wrapped::WrappedReport::demo_2026(),
        window,
        cx,
    );
    if !slide.is_empty() {
        story.update(cx, |story, cx| story.jump_to(&slide, window, cx));
    }
}

/// Whether the newest listen kept started this calendar year, in local time.
fn heard_this_year(plays: &[surco_engine::replay::Play]) -> bool {
    use chrono::{Datelike, Local, TimeZone};
    let year = Local::now().year();
    plays
        .last()
        .and_then(|play| Local.timestamp_opt(play.at, 0).single())
        .is_some_and(|at| at.year() == year)
}
