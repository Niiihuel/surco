//! The first run, after Spotify's sign-up: a screen of its own per step, black, bold titles,
//! pill buttons, genres as coloured tiles and artists as round photos. Phones and desktops alike;
//! on a desktop the steps keep a phone's width in the middle of the window.

use std::sync::{Arc, LazyLock};
use std::time::Instant;

use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::Input,
    },
    prelude::*,
    *,
};
use surco_core::ArtistRef;
use surco_engine::state::onboarding::Step;
use surco_engine::{i18n, UiAction};

use crate::host::SurcoApp;
use crate::icons::glyph;
use crate::theme::{encore, ACCENT, TEXT_PRIMARY, TEXT_SECONDARY};
use crate::ui::genres::GENRES;
use crate::ui::skeleton::{shimmer_box, shimmer_circle};

use super::{localization_args, localized, text, Cx};

/// What the engine asks for before the artists' step may end.
const FEWEST_ARTISTS: usize = 3;
const STEP_MAX_WIDTH: f32 = 520.;
const PICKER_MAX_WIDTH: f32 = 680.;
const STEP_SIDE_PADDING: f32 = 24.;
const ARTIST_COLUMN_GAP: f32 = 16.;
const ARTIST_AVATAR_MAX: f32 = 96.;
const ARTIST_TILE_MIN: f32 = 84.;
const GENRE_TILE_MIN: f32 = 126.;
const GENRE_GAP: f32 = 12.;

fn columns(width: f32, minimum: f32, gap: f32) -> u16 {
    (((width + gap) / (minimum + gap)) as u16).max(1)
}

static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../../assets/icon-rounded.png").to_vec(),
    ))
});

pub(super) fn screen(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(ob) = app.bridge.state.onboarding.clone() else {
        return div();
    };
    let (top, bottom) = crate::safe_area();
    let phone = crate::ui::mobile_layout();
    let max_width = if phone && matches!(ob.step, Step::Genres | Step::Artists) {
        PICKER_MAX_WIDTH
    } else {
        STEP_MAX_WIDTH
    };
    let visible = window.fully_visible_bounds();
    let insets = window.insets().safe_area;
    let left = f32::from(insets.left);
    let right = f32::from(insets.right);
    let content_width = (f32::from(window.viewport_size().width) - left - right).min(max_width)
        - 2. * STEP_SIDE_PADDING;
    let bottom = bottom
        .max(f32::from(window.viewport_size().height - visible.bottom()))
        .max(crate::keyboard_bottom_inset());
    let body = match ob.step {
        Step::Welcome => welcome(app, window, cx),
        Step::Bring => {
            let receive_ui = div()
                .pt_2()
                .pb_6()
                .child(super::handoff::receive(app, window, cx, phone));
            step(header(text("common-onboarding-bring-title"), false, cx)).child(scroll(
                "onboarding-bring",
                receive_ui,
                window,
                cx,
            ))
        }
        Step::Name => {
            let field = field(
                app,
                "onboarding-name",
                &ob.name,
                "common-onboarding-name-placeholder",
                0x535353,
                window,
                cx,
            );
            step(header("", false, cx))
                .child(heading(text("common-onboarding-name")))
                .child(field)
                .child(
                    div()
                        .mt_2()
                        .text_xs()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(text("common-onboarding-name-detail")),
                )
                .child(div().flex_1().min_h_0())
                .child(footer().justify_center().child(pill(
                    "onboarding-next",
                    text("common-onboarding-next"),
                    if ob.name.trim().is_empty() {
                        Pill::Off
                    } else {
                        Pill::White
                    },
                    cx,
                )))
        }
        Step::Genres => step(header(text("common-onboarding-genres"), ob.taste_only, cx))
            .child(lead(text("common-onboarding-genres-detail")))
            .child(scroll(
                "onboarding-genres",
                genres(&ob.genres, content_width, cx),
                window,
                cx,
            ))
            .child(
                footer()
                    .child(link("onboarding-skip", text("common-onboarding-skip"), cx))
                    .child(pill(
                        "onboarding-next",
                        text("common-onboarding-next"),
                        Pill::White,
                        cx,
                    )),
            ),
        Step::Artists => {
            let search = field(
                app,
                "onboarding-search",
                &ob.query,
                "common-onboarding-search",
                0xFFFFFF,
                window,
                cx,
            );
            let left = FEWEST_ARTISTS.saturating_sub(ob.picked.len());
            let q = ob.query.trim();
            let searching = ob.is_searching();
            let local_matches: Vec<_> = if !q.is_empty() && ob.found.is_empty() {
                let needle = surco_core::discover::plain(q);
                ob.pool
                    .iter()
                    .chain(
                        ob.picked
                            .iter()
                            .filter(|picked| !ob.pool.iter().any(|artist| artist.id == picked.id)),
                    )
                    .filter(|a| {
                        !needle.is_empty() && surco_core::discover::plain(&a.name).contains(&needle)
                    })
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            let shown: &[ArtistRef] = if q.is_empty() {
                &ob.pool
            } else if !ob.found.is_empty() {
                &ob.found
            } else {
                &local_matches
            };
            let columns = columns(content_width, ARTIST_TILE_MIN, ARTIST_COLUMN_GAP);
            let column_width =
                (content_width + ARTIST_COLUMN_GAP) / f32::from(columns) - ARTIST_COLUMN_GAP;
            let avatar_size = column_width.clamp(0., ARTIST_AVATAR_MAX);
            let mut grid = div()
                .grid()
                .grid_cols(columns)
                .gap_x(px(ARTIST_COLUMN_GAP))
                .gap_y_5();
            for artist in shown {
                let picked = ob.picked.iter().any(|p| p.id == artist.id);
                grid = grid.child(artist_tile(app, artist, picked, avatar_size, cx));
            }
            // While artists are loading (initial pool or debounced search), show shimmering slots.
            if searching && shown.is_empty() {
                let motion = app.bridge.state.motion;
                for at in 0..usize::from(columns) * 3 {
                    grid = grid.child(
                        artist_tile_layout()
                            .child(shimmer_circle(
                                format!("onboarding-wait-{at}"),
                                avatar_size,
                                motion,
                            ))
                            .child(div().h(px(16.)).flex().items_center().child(shimmer_box(
                                format!("onboarding-wait-name-{at}"),
                                px(64.0_f32.min(avatar_size)).into(),
                                px(10.),
                                5.,
                                motion,
                            ))),
                    );
                }
            }
            let status = if left > 0 {
                localized!("common-onboarding-left", count = left)
            } else {
                localized!("common-onboarding-chosen", count = ob.picked.len())
            };
            let content = div()
                .flex()
                .flex_col()
                .gap_4()
                .py_4()
                .when(q.is_empty(), |d| d.children(artist_genres(&ob.genres)))
                .child(grid)
                .when(!searching && shown.is_empty(), |d| {
                    d.child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT_SECONDARY))
                            .child(text("common-no-results")),
                    )
                    .when(q.is_empty(), |d| {
                        d.child(pill(
                            "onboarding-retry",
                            text("common-retry"),
                            Pill::Outline,
                            cx,
                        ))
                    })
                });
            step(header(text("common-onboarding-artists"), ob.taste_only, cx))
                .child(search)
                .child(scroll("onboarding-artists", content, window, cx))
                .child(
                    footer()
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT_SECONDARY))
                                .child(status),
                        )
                        .child(pill(
                            "onboarding-next",
                            text("common-onboarding-ready"),
                            if left > 0 { Pill::Off } else { Pill::White },
                            cx,
                        )),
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
            .child(
                div()
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .text_center()
                    .child(localized!("common-onboarding-done", name = ob.name.trim())),
            )
            .child(
                div()
                    .text_center()
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(text("common-onboarding-done-detail")),
            )
            .child(div().w_full().max_w(px(320.)).mt_4().child(pill(
                "onboarding-done",
                text("common-onboarding-home"),
                Pill::Green,
                cx,
            ))),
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
        .pl(px(left))
        .pr(px(right))
        .child(
            div()
                .w_full()
                .max_w(px(max_width))
                .h_full()
                .flex()
                .flex_col()
                .child(body),
        )
}

/// The welcome's wall: columns of genres that
/// drift past endlessly, each column at its own pace and the next one the other way.
const WALL_COLUMNS: usize = 4;
const WALL_TILE: f32 = 120.;
const WALL_GAP: f32 = 12.;
/// Points a second the wall drifts at, before each column's own pace.
const WALL_SPEED: f32 = 22.;
static WALL_START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn wall(still: bool, window: &mut Window) -> Div {
    if !still {
        window.request_animation_frame();
    }
    let seconds = if still {
        0.
    } else {
        WALL_START.elapsed().as_secs_f32()
    };
    let mut row = div()
        .absolute()
        .inset_0()
        .flex()
        .justify_center()
        .gap(px(WALL_GAP));
    for index in 0..WALL_COLUMNS {
        let column = || GENRES.iter().skip(index).step_by(WALL_COLUMNS);
        // One turn of the column; drawn three times over, it loops without a seam.
        let turn = column().count() as f32 * (WALL_TILE + WALL_GAP);
        // Drift Wall's pace for a column: fixed, from 0.55 to 1.45 of the wall's, by the golden ratio.
        let pace = 1. + 0.45 * ((index as f32 * 0.618_034 + 0.35).fract() * 2. - 1.);
        let way = if index % 2 == 0 { 1. } else { -1. };
        let offset = (turn * (index as f32 * 0.37).fract() + seconds * WALL_SPEED * pace * way)
            .rem_euclid(turn);
        row = row.child(
            div()
                .relative()
                .top(px(-offset))
                .w(px(WALL_TILE))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(WALL_GAP))
                .children((0..3).flat_map(|_| {
                    column().map(|genre| {
                        div()
                            .size(px(WALL_TILE))
                            .flex_shrink_0()
                            .p_3()
                            .rounded(px(encore::RADIUS_BASE))
                            .bg(rgb(genre.color))
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .child(genre.label)
                    })
                })),
        );
    }
    row
}

// Spotify's start: what one can play drifting past, then the mark, the promise and two pills.
fn welcome(app: &SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let wall = wall(app.bridge.state.settings.reduce_motion, window);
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
                // The wall fades into the page at every edge, as Drift Wall's vignette, most at the foot.
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x12121200), 0.3),
                    linear_color_stop(rgb(encore::BACKGROUND_BASE), 1.),
                )))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(rgb(encore::BACKGROUND_BASE), 0.),
                    linear_color_stop(rgba(0x12121200), 0.18),
                )))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    90.,
                    linear_color_stop(rgb(encore::BACKGROUND_BASE), 0.),
                    linear_color_stop(rgba(0x12121200), 0.15),
                )))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    90.,
                    linear_color_stop(rgba(0x12121200), 0.85),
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
                .child(
                    div()
                        .text_size(px(28.))
                        .line_height(px(34.))
                        .font_weight(FontWeight::BOLD)
                        .text_center()
                        .child(text("common-onboarding-welcome")),
                )
                .child(
                    div()
                        .text_center()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(text("common-onboarding-welcome-detail")),
                )
                .child(
                    div()
                        .w_full()
                        .mt_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(pill(
                            "onboarding-fresh",
                            text("common-onboarding-fresh"),
                            Pill::Green,
                            cx,
                        ))
                        .child(pill(
                            "onboarding-bring",
                            text("common-onboarding-bring"),
                            Pill::Outline,
                            cx,
                        )),
                ),
        )
}

fn step(header: Div) -> Div {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .px(px(STEP_SIDE_PADDING))
        .child(header)
}

/// Reserve equal space on both ends so the title stays centered as it wraps. Opened from
/// Settings, the far end closes without a change.
fn header(title: &'static str, close: bool, cx: &mut Cx<'_>) -> Div {
    const BACK_TARGET: f32 = 44.;
    const TITLE_GAP: f32 = 8.;
    let round = |id: &'static str, icon: &'static str| {
        div()
            .id(id)
            .size(px(BACK_TARGET))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(
                div()
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgb(encore::BACKGROUND_ELEVATED_BASE))
                    .child(glyph(icon, 18., TEXT_PRIMARY)),
            )
    };
    let back = round("onboarding-back", "chevron-left");
    div()
        .mx(px(-8.))
        .min_h(px(56.))
        .py_1()
        .when(!close, |d| d.pr(px(BACK_TARGET + TITLE_GAP)))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(TITLE_GAP))
        .child(on_tap(back, "onboarding-back", cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_base()
                .line_height(px(20.))
                .font_weight(FontWeight::BOLD)
                .text_center()
                .whitespace_normal()
                .child(title),
        )
        .when(close, |d| {
            d.child(on_tap(
                round("onboarding-cancel", "close"),
                "onboarding-cancel",
                cx,
            ))
        })
}

fn heading(label: &'static str) -> Div {
    div()
        .mt_6()
        .mb_2()
        .text_size(px(24.))
        .font_weight(FontWeight::BOLD)
        .child(label)
}

fn lead(label: &'static str) -> Div {
    div()
        .mt_2()
        .mb_4()
        .text_sm()
        .text_color(rgb(TEXT_SECONDARY))
        .child(label)
}

fn footer() -> Div {
    div()
        .flex_shrink_0()
        .py_4()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
}

/// A list that scrolls under what is above it: once scrolled, a shade eases in at its top,
/// as the desktop's lyrics do, so nothing reads as cut against the search or the title.
fn scroll(id: &'static str, content: Div, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let handle = window
        .use_keyed_state(id, cx, |_, _| ScrollHandle::default())
        .read(cx)
        .clone();
    let scrolled = f32::from(handle.offset().y) < -0.5;
    let base = rgb(encore::BACKGROUND_BASE);
    let shade = |top: bool| {
        let (from, to) = if top {
            (base, base.alpha(0.))
        } else {
            (base.alpha(0.), base)
        };
        div()
            .absolute()
            .left_0()
            .right_0()
            .h(px(28.))
            .when(top, |d| d.top_0())
            .when(!top, |d| d.bottom_0())
            .bg(linear_gradient(
                180.,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ))
    };
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .child(
            div()
                .id(id)
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&handle)
                .child(content),
        )
        .when(scrolled, |d| {
            d.child(shade(true).with_animation(
                SharedString::from(format!("{id}-shade")),
                Animation::new(std::time::Duration::from_millis(180)),
                |shade, t| shade.opacity(t),
            ))
        })
        .child(shade(false))
}

fn on_tap(element: Stateful<Div>, action: &'static str, cx: &mut Cx<'_>) -> Stateful<Div> {
    element.on_click(cx.listener(move |app, _, window, cx| {
        if crate::ui::mobile_layout() {
            app.dismiss_keyboard(window, cx);
        }
        app.dispatch(UiAction::Clicked { id: action.into() }, cx);
    }))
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
        .when(kind == Pill::Outline, |d| {
            d.border_1().border_color(rgb(0x878787))
        })
        .child(label);
    if kind == Pill::Off {
        pill
    } else {
        on_tap(pill.cursor_pointer(), id, cx)
    }
}

fn link(id: &'static str, label: &'static str, cx: &mut Cx<'_>) -> Stateful<Div> {
    on_tap(
        div()
            .id(id)
            .px_2()
            .py_3()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_SECONDARY))
            .cursor_pointer()
            .child(label),
        id,
        cx,
    )
}

/// A field on a solid ground: grey for the name, white for the search, as Spotify draws them.
#[allow(clippy::too_many_arguments)]
fn field(
    app: &mut SurcoApp,
    id: &str,
    value: &str,
    placeholder: &str,
    ground: u32,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let entity = app.text_input(id, value, text(placeholder), window, cx);
    let focus = entity.focus_handle(cx);
    if app.bridge.state.focus.as_deref() == Some(id) {
        app.bridge.state.focus.take();
        focus.focus(window, cx);
    }
    let phone = crate::ui::mobile_layout();
    let focused = focus.is_focused(window);
    let ink = if ground == 0xFFFFFF {
        0x121212
    } else {
        TEXT_PRIMARY
    };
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
        .when(phone, |d| {
            d.on_mouse_down_out(cx.listener(move |app, _, window, cx| {
                if focus.is_focused(window) {
                    app.dismiss_keyboard(window, cx);
                }
            }))
        })
        .when(ground == 0xFFFFFF, |d| d.child(glyph("search", 20., ink)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&entity).appearance(false).text_color(rgb(ink))),
        )
        .when(phone && focused, |d| {
            d.child(
                Button::new("onboarding-dismiss-keyboard")
                    .text()
                    .size(px(44.))
                    .mr(px(-8.))
                    .p_0()
                    .rounded_full()
                    .accessibility_label(text("common-dismiss-keyboard"))
                    .on_click(cx.listener(|app, _, window, cx| app.dismiss_keyboard(window, cx)))
                    .child(glyph("chevron-down", 20., ink)),
            )
        })
}

fn genres(chosen: &[String], width: f32, cx: &mut Cx<'_>) -> Div {
    let mut grid = div()
        .grid()
        .grid_cols(columns(width, GENRE_TILE_MIN, GENRE_GAP))
        .gap(px(GENRE_GAP))
        .pb_4();
    for genre in &GENRES {
        let picked = chosen.iter().any(|query| query == genre.query);
        let action = format!("onboarding-genre:{}", genre.query);
        grid = grid.child(
            div()
                .id(SharedString::from(action.clone()))
                .relative()
                .h(px(88.))
                .p_3()
                .rounded(px(encore::RADIUS_LG))
                .overflow_hidden()
                .bg(rgb(genre.color))
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: action.clone() }, cx)
                }))
                .children(genre.cover(54.).map(|cover| {
                    div()
                        .absolute()
                        .right_2()
                        .bottom_1()
                        .rounded(px(4.))
                        .shadow_sm()
                        .child(cover)
                }))
                .child(
                    div()
                        .relative()
                        .text_base()
                        .line_height(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .child(genre.label),
                )
                .when(picked, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(encore::RADIUS_LG))
                            .border_2()
                            .border_color(rgb(TEXT_PRIMARY)),
                    )
                    .child(check().absolute().left_3().bottom_2())
                }),
        );
    }
    grid
}

fn artist_genres(chosen: &[String]) -> Option<Div> {
    let chips: Vec<_> = chosen
        .iter()
        .filter_map(|query| {
            let genre = GENRES.iter().find(|genre| genre.query == query)?;
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_1()
                    .pr_2p5()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(encore::BACKGROUND_ELEVATED_BASE))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .child(genre.cover(24.)?)
                    .child(genre.label),
            )
        })
        .collect();
    (!chips.is_empty()).then(|| div().flex().flex_wrap().gap_2().children(chips))
}

fn artist_tile_layout() -> Div {
    div().min_w_0().flex().flex_col().items_center().gap_2()
}

fn artist_tile(
    app: &mut SurcoApp,
    artist: &ArtistRef,
    picked: bool,
    avatar_size: f32,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let url = artist.artwork_url.as_deref();
    let art = app.cover(url);
    let pending = url.is_some_and(|url| app.bridge.state.cover_coming(url));
    let action = format!("onboarding-artist:{}", artist.id);
    artist_tile_layout()
        .id(SharedString::from(action.clone()))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx)
        }))
        .child(
            div()
                .relative()
                .child(
                    crate::ui::skeleton::artwork(
                        "portrait",
                        art,
                        pending,
                        avatar_size,
                        avatar_size * 0.5,
                        app.bridge.state.motion,
                    )
                    .when(picked, |d| d.opacity(0.6)),
                )
                .when(picked, |d| d.child(check().absolute().right_0().bottom_0())),
        )
        .child(
            div()
                .w_full()
                .text_xs()
                .line_height(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_center()
                .truncate()
                .child(artist.name.clone()),
        )
}

fn check() -> Div {
    div()
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgb(ACCENT))
        .child(glyph("check", 14., 0x000000))
}

#[cfg(test)]
mod tests {
    use super::{columns, ARTIST_COLUMN_GAP, ARTIST_TILE_MIN, GENRE_GAP, GENRE_TILE_MIN};

    #[test]
    fn pickers_fit_their_available_width() {
        for (width, genres, artists) in [(272., 2, 2), (327., 2, 3), (552., 4, 5), (632., 4, 6)] {
            assert_eq!(columns(width, GENRE_TILE_MIN, GENRE_GAP), genres);
            assert_eq!(columns(width, ARTIST_TILE_MIN, ARTIST_COLUMN_GAP), artists);
        }
    }
}
