//! The annual Wrapped story mounted from Replay.
#![forbid(unsafe_code)]

mod components;
pub(crate) mod drawer;
mod fx;
pub(in crate::ui) mod hub;
mod input;
mod motion;
mod share_card;
mod slides;
mod story;
mod text_fit;
pub(crate) mod tokens;

pub(crate) use fx::card_art::still_art;
pub(crate) use fx::{FieldKind, RampTheme, ThermalSpec};
pub(crate) use story::WrappedStory;

use crate::host::SurcoApp;
use gpui_kit::*;
use slides::Slide;

fn open_year(
    app: &mut SurcoApp,
    chapter: Option<Slide>,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) {
    if app.wrapped_story.is_some() {
        return;
    }
    if let Some((report, commands)) = app.bridge.state.prepare_wrapped() {
        app.send(commands);
        open(app, report, chapter, window, cx);
    }
}

/// Mounts the story over the app; it comes back to what was playing when it closes.
fn open(
    app: &mut SurcoApp,
    report: surco_engine::wrapped::WrappedReport,
    chapter: Option<Slide>,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Entity<WrappedStory> {
    let return_focus = window.focused(cx).unwrap_or_else(|| app.root_focus.clone());
    let motion = app.bridge.state.motion && !app.bridge.state.settings.reduce_motion;
    let host = cx.weak_entity();
    let story = cx.new(|cx| WrappedStory::new(report, chapter, motion, host, return_focus, window, cx));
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
    let report = surco_engine::wrapped::WrappedReport::demo_2026();
    let commands = app.bridge.state.begin_wrapped(&report);
    app.send(commands);
    let story = open(app, report, None, window, cx);
    if !slide.is_empty() {
        // `TopTracks+top20` also opens that slide's top-20 drawer; `+top20-open` unfolds its first row.
        let (slide, top20, unfold) = match slide.split_once('+') {
            Some((slide, extra)) => (slide.to_owned(), true, extra == "top20-open"),
            None => (slide, false, false),
        };
        story.update(cx, |story, cx| {
            story.jump_to(&slide, window, cx);
            if top20 {
                story.perform(story::StoryAction::Top20, window, cx);
            }
            if let Some(drawer) = story.drawer_mut().filter(|_| unfold) {
                drawer.expanded = Some((0, std::time::Instant::now()));
            }
        });
    }
}
