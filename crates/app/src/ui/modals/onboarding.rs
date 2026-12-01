//! The first run, after Spotify's sign-up: a screen of its own per step, black, bold titles,
//! pill buttons, genres as coloured tiles and artists as round photos. Phones and desktops alike;
//! on a desktop the steps keep a phone's width in the middle of the window.

use std::sync::{Arc, LazyLock};

use gpui_kit::{component::input::Input, prelude::*, *};
use surco_engine::state::onboarding::Step;
use surco_engine::{i18n, UiAction};

use crate::host::SurcoApp;
use crate::icons::glyph;
use crate::theme::{encore, ACCENT, TEXT_PRIMARY, TEXT_SECONDARY};
use crate::ui::pages::BROWSE_GENRES;
use crate::ui::skeleton::{shimmer_box, shimmer_circle};

use super::{localization_args, localized, text, Cx};

/// What the engine asks for before the artists' step may end.
const FEWEST_ARTISTS: usize = 3;

static LOGO: LazyLock<Arc<Image>> =
    LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../../assets/icon-rounded.png").to_vec())));

pub(super) fn screen(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(ob) = app.bridge.state.onboarding.clone() else {
        return div();
    };
    let (top, bottom) = crate::safe_area();
    let phone = crate::ui::mobile_layout();
    let body = match ob.step {
        Step::Welcome => welcome(cx),
        Step::Bring => {
            let receive_ui = div()
                .pt_2()
                .pb_6()
                .child(super::handoff::receive(app, window, cx, phone));
            step(header(text("common-onboarding-bring-title"), cx))
                .child(lead(text("common-onboarding-bring-detail")))
                .child(scroll("onboarding-bring", receive_ui, window, cx))
        }
        Step::Name => {
            let field = field(app, "onboarding-name", &ob.name, "common-onboarding-name-placeholder", 0x535353, window, cx);
            step(header("", cx))
                .child(heading(text("common-onboarding-name")))
                .child(field)
                .child(div().mt_2().text_xs().text_color(rgb(TEXT_SECONDARY)).child(text("common-onboarding-name-detail")))
                .child(div().flex_1())
                .child(footer().justify_center().child(pill("onboarding-next", text("common-onboarding-next"), if ob.name.trim().is_empty() { Pill::Off } else { Pill::White }, cx)))
        }
        Step::Genres => step(header(text("common-onboarding-genres"), cx))
            .child(lead(text("common-onboarding-genres-detail")))
            .child(scroll("onboarding-genres", genres(&ob.genres, cx), window, cx))
            .child(
                footer()
                    .child(link("onboarding-skip", text("common-onboarding-skip"), cx))
                    .child(pill("onboarding-next", text("common-onboarding-next"), Pill::White, cx)),
            ),
        Step::Artists => {
            let search = field(app, "onboarding-search", &ob.query, "common-onboarding-search", 0xFFFFFF, window, cx);
            let left = FEWEST_ARTISTS.saturating_sub(ob.picked.len());
            let q = ob.query.trim();
            let searching = ob.is_searching();
            let local_matches: Vec<_> = if !q.is_empty() && ob.found.is_empty() {
                let needle = surco_core::discover::plain(q);
                ob.pool
                    .iter()
                    .chain(&ob.picked)
                    .filter(|a| !needle.is_empty() && surco_core::discover::plain(&a.name).contains(&needle))
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            let shown: &[surco_core::ArtistRef] = if q.is_empty() {
                &ob.pool
            } else if !ob.found.is_empty() {
                &ob.found
            } else {
                &local_matches
            };
            let mut grid = div().flex().flex_wrap().pt_2().pb_4();
            for artist in shown {
                let picked = ob.picked.iter().any(|p| p.id == artist.id);
                grid = grid.child(artist_tile(app, &artist.id, &artist.name, artist.artwork_url.as_deref(), picked, cx));
            }
            // While artists are loading (initial pool or debounced search), show shimmering slots.
            if searching && (q.is_empty() && ob.pool.is_empty() || !q.is_empty() && ob.found.is_empty()) {
                let motion = app.bridge.state.motion;
                let slots = if shown.is_empty() { 12 } else { 6 };
                for at in 0..slots {
                    grid = grid.child(div().w(relative(1. / 3.)).p_2().flex().flex_col().items_center().gap_2()
                        .child(shimmer_circle(format!("onboarding-wait-{at}"), 96., motion))
                        .child(shimmer_box(format!("onboarding-wait-name-{at}"), px(64.).into(), px(10.), 5., motion)));
                }
            }
            let status = if left > 0 { localized!("common-onboarding-left", count = left) } else { localized!("common-onboarding-chosen", count = ob.picked.len()) };
            step(header(text("common-onboarding-artists"), cx))
                .child(search)
                .child(scroll("onboarding-artists", grid, window, cx))
                .child(
                    footer()
                        .child(div().text_sm().text_color(rgb(TEXT_SECONDARY)).child(status))
                        .child(pill("onboarding-next", text("common-onboarding-ready"), if left > 0 { Pill::Off } else { Pill::White }, cx)),
                )
        }
        Step::Done => div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .px_6()
            .child(img(LOGO.clone()).size(px(64.)))
            .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).text_center().child(localized!("common-onboarding-done", name = ob.name.trim())))
            .child(div().text_center().text_color(rgb(TEXT_SECONDARY)).child(text("common-onboarding-done-detail")))
            .child(div().w_full().max_w(px(320.)).mt_4().child(pill("onboarding-done", text("common-onboarding-home"), Pill::Green, cx))),
    };
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .justify_center()
        .bg(rgb(encore::BACKGROUND_BASE))
        .text_color(rgb(TEXT_PRIMARY))
        .pt(px(top))
        .pb(px(bottom))
        .child(div().w_full().max_w(px(520.)).h_full().flex().flex_col().child(body))
}

// Spotify's start: what one can play laid out large, then the mark, the promise and two pills.
fn welcome(cx: &mut Cx<'_>) -> Div {
    let mut wall = div().flex().flex_wrap().justify_center().gap_2().p_2();
    for (index, (label, _, color)) in BROWSE_GENRES.iter().enumerate() {
        let round = index % 3 == 1;
        wall = wall.child(
            div()
                .size(px(112.))
                .flex_shrink_0()
                .p_3()
                .when(round, |d| d.rounded_full().items_center().justify_center().flex())
                .when(!round, |d| d.rounded(px(encore::RADIUS_BASE)))
                .bg(rgb(*color))
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .child(*label),
        );
    }
    div()
        .flex_1()
        .flex()
        .flex_col()
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(wall.opacity(0.85))
                // The wall fades into the page, as Spotify's covers do.
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x12121200), 0.3),
                    linear_color_stop(rgb(encore::BACKGROUND_BASE), 1.),
                ))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .px_8()
                .pb_8()
                .child(img(LOGO.clone()).size(px(56.)))
                .child(div().text_size(px(28.)).line_height(px(34.)).font_weight(FontWeight::BOLD).text_center().child(text("common-onboarding-welcome")))
                .child(div().text_center().text_color(rgb(TEXT_SECONDARY)).child(text("common-onboarding-welcome-detail")))
                .child(div().w_full().mt_4().flex().flex_col().gap_3()
                    .child(pill("onboarding-fresh", text("common-onboarding-fresh"), Pill::Green, cx))
                    .child(pill("onboarding-bring", text("common-onboarding-bring"), Pill::Outline, cx))),
        )
}

fn step(header: Div) -> Div {
    div().flex_1().min_h_0().flex().flex_col().px_6().child(header)
}

/// A back chevron and the step's title, centred over it as Spotify's are.
fn header(title: &'static str, cx: &mut Cx<'_>) -> Div {
    let back = div()
        .id("onboarding-back")
        .absolute()
        .left(px(-8.))
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgb(encore::BACKGROUND_ELEVATED_BASE))
        .cursor_pointer()
        .child(glyph("chevron-left", 18., TEXT_PRIMARY));
    div()
        .relative()
        .h(px(56.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(on_tap(back, "onboarding-back", cx))
        .child(div().px_10().text_base().font_weight(FontWeight::BOLD).text_center().child(title))
}

fn heading(label: &'static str) -> Div {
    div().mt_6().mb_2().text_size(px(24.)).font_weight(FontWeight::BOLD).child(label)
}

fn lead(label: &'static str) -> Div {
    div().mt_2().mb_4().text_sm().text_color(rgb(TEXT_SECONDARY)).child(label)
}

fn footer() -> Div {
    div().flex_shrink_0().py_4().flex().items_center().justify_between().gap_4()
}

/// A list that scrolls under what is above it: once scrolled, a shade eases in at its top,
/// as the desktop's lyrics do, so nothing reads as cut against the search or the title.
fn scroll(id: &'static str, content: Div, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let handle = window.use_keyed_state(id, cx, |_, _| ScrollHandle::default()).read(cx).clone();
    let scrolled = f32::from(handle.offset().y) < -0.5;
    let base = rgb(encore::BACKGROUND_BASE);
    let shade = |top: bool| {
        let (from, to) = if top { (base, base.alpha(0.)) } else { (base.alpha(0.), base) };
        div().absolute().left_0().right_0().h(px(28.)).when(top, |d| d.top_0()).when(!top, |d| d.bottom_0())
            .bg(linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
    };
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .child(div().id(id).size_full().overflow_y_scroll().track_scroll(&handle).child(content))
        .when(scrolled, |d| {
            d.child(shade(true).with_animation(SharedString::from(format!("{id}-shade")), Animation::new(std::time::Duration::from_millis(180)), |shade, t| shade.opacity(t)))
        })
        .child(shade(false))
}

fn on_tap(element: Stateful<Div>, action: &'static str, cx: &mut Cx<'_>) -> Stateful<Div> {
    element.on_click(cx.listener(move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: action.into() }, cx)))
}

#[derive(Clone, Copy, PartialEq)]
enum Pill {
    Green,
    White,
    Outline,
    /// Not yet: the step needs more first.
    Off,
}

fn pill(id: &'static str, label: &'static str, kind: Pill, cx: &mut Cx<'_>) -> Stateful<Div> {
    let (bg, fg) = match kind {
        Pill::Green => (rgb(ACCENT), rgb(0x000000)),
        Pill::White => (rgb(0xFFFFFF), rgb(0x000000)),
        Pill::Outline => (rgba(0x00000000), rgb(TEXT_PRIMARY)),
        Pill::Off => (rgb(0x535353), rgb(0x9A9A9A)),
    };
    let pill = div()
        .id(id)
        .h(px(48.))
        .px_8()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(bg)
        .text_color(fg)
        .font_weight(FontWeight::BOLD)
        .when(kind == Pill::Outline, |d| d.border_1().border_color(rgb(0x878787)))
        .child(label);
    if kind == Pill::Off { pill } else { on_tap(pill.cursor_pointer(), id, cx) }
}

fn link(id: &'static str, label: &'static str, cx: &mut Cx<'_>) -> Stateful<Div> {
    on_tap(div().id(id).px_2().py_3().font_weight(FontWeight::BOLD).text_color(rgb(TEXT_SECONDARY)).cursor_pointer().child(label), id, cx)
}

/// A field on a solid ground: grey for the name, white for the search, as Spotify draws them.
#[allow(clippy::too_many_arguments)]
fn field(app: &mut SurcoApp, id: &str, value: &str, placeholder: &str, ground: u32, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let entity = app.text_input(id, value, text(placeholder), window, cx);
    if app.bridge.state.focus.as_deref() == Some(id) {
        app.bridge.state.focus.take();
        entity.focus_handle(cx).focus(window, cx);
    }
    let ink = if ground == 0xFFFFFF { 0x121212 } else { TEXT_PRIMARY };
    div()
        .h(px(48.))
        .px_3()
        .gap_2()
        .flex_shrink_0()
        .flex()
        .items_center()
        .rounded(px(encore::RADIUS_BASE))
        .bg(rgb(ground))
        .text_color(rgb(ink))
        .when(ground == 0xFFFFFF, |d| d.child(glyph("search", 20., ink)))
        .child(div().flex_1().min_w_0().child(Input::new(&entity).appearance(false).text_color(rgb(ink))))
}

fn genres(chosen: &[String], cx: &mut Cx<'_>) -> Div {
    let mut grid = div().flex().flex_wrap().mx(px(-6.)).pb_4();
    for (label, slug, color) in BROWSE_GENRES {
        let picked = chosen.iter().any(|genre| genre == slug);
        let action = format!("onboarding-genre:{slug}");
        grid = grid.child(
            div().w(relative(0.5)).p(px(6.)).child(
                div()
                    .id(SharedString::from(action.clone()))
                    .relative()
                    .h(px(88.))
                    .p_3()
                    .rounded(px(encore::RADIUS_LG))
                    .bg(rgb(*color))
                    .cursor_pointer()
                    .when(picked, |d| d.border_2().border_color(rgb(0xFFFFFF)))
                    .on_click(cx.listener(move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: action.clone() }, cx)))
                    .child(div().text_base().font_weight(FontWeight::BOLD).child(*label))
                    .when(picked, |d| d.child(check().absolute().right_2().bottom_2())),
            ),
        );
    }
    grid
}

fn artist_tile(app: &mut SurcoApp, id: &str, name: &str, artwork: Option<&str>, picked: bool, cx: &mut Cx<'_>) -> Div {
    let art = app.cover(artwork);
    let action = format!("onboarding-artist:{id}");
    div().w(relative(1. / 3.)).p_2().child(
        div()
            .id(SharedString::from(action.clone()))
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| app.dispatch(UiAction::Clicked { id: action.clone() }, cx)))
            .child(
                div()
                    .relative()
                    .child(
                        // GPUI clips to rectangles, so the photo carries the circle itself.
                        div()
                            .size(px(96.))
                            .rounded_full()
                            .bg(rgb(encore::BACKGROUND_ELEVATED_BASE))
                            .children(art.map(|art| img(art).size_full().object_fit(ObjectFit::Cover).rounded_full()))
                            .when(picked, |d| d.opacity(0.6)),
                    )
                    .when(picked, |d| d.child(check().absolute().right_0().bottom_0())),
            )
            .child(div().w_full().text_xs().font_weight(FontWeight::BOLD).text_center().truncate().child(name.to_owned())),
    )
}

fn check() -> Div {
    div().size(px(26.)).flex().items_center().justify_center().rounded_full().bg(rgb(ACCENT)).child(glyph("check", 14., 0x000000))
}
