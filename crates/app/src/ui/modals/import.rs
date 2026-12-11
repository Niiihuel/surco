//! Import as one full-window screen in the Wrapped story's style: a TuneMyMusic-like flow of
//! platform, source, review, progress and result, under a still spectral hero band.

use surco_engine::{
    import::PendingList,
    state::{ImportSource, ImportStep},
};

use crate::icons::bundled_glyph;

use super::wrapped::{still_art, FieldKind, RampTheme, ThermalSpec};
use super::*;

const GROUND: u32 = 0x1c1c1c;
const TILE: u32 = 0x262626;
const TILE_HOVER: u32 = 0x303030;
const LILAC: u32 = 0xa9a0ff;
const CORAL: u32 = 0xf99498;
const LIME: u32 = 0xc9f56c;
const INK: u32 = 0xfaf9f6;
const MUTED: u32 = 0xffffffb3;

/// What the screen shows: a wizard step, the running import, or its failure.
enum Phase {
    Step(ImportStep),
    Running(Option<(usize, usize)>),
    Failed(String),
}

/// Full-window import screen on desktop and phones; `None` when no import is open or running.
pub(super) fn screen(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let Some(phase) = current_phase(&app.bridge.state) else {
        return div();
    };
    let state = &app.bridge.state;
    let phone = crate::ui::mobile_layout();
    let (top, bottom) = if phone { crate::safe_area() } else { (0., 0.) };
    let source = state.import_source;
    let link = state.importing.clone().unwrap_or_default();
    let filter = state.import_filter.clone();
    let closing = if state.importing.is_some() {
        "import-cancel"
    } else {
        "import-hide"
    };
    let missing_key = source == ImportSource::LastFm && state.lastfm_import_key().is_none();

    let (field, theme, title, subtitle) = hero_copy(&phase, source);
    let back = matches!(
        phase,
        Phase::Step(ImportStep::Input { .. } | ImportStep::Review { .. })
    );
    let step = match &phase {
        Phase::Step(ImportStep::Choose) => 0,
        Phase::Step(ImportStep::Input { .. }) => 1,
        Phase::Step(ImportStep::Review { .. }) => 2,
        _ => 3,
    };
    let top_bar = top_bar(step, ink_of(theme), back, closing, cx);
    let band = hero(phone, field, theme, title, subtitle);
    let main = step_body(app, &phase, &filter, phone, window, cx);
    let footer = footer(&phase, source, &link, missing_key, phone, cx);

    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgb(GROUND))
        .flex()
        .flex_col()
        .items_center()
        .pt(px(top + 12.))
        .pb(px(bottom + 16.))
        .child(
            div()
                .w_full()
                .max_w(px(720.))
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .px(px(if phone { 20. } else { 32. }))
                .child(top_bar)
                .child(band)
                .child(main)
                .child(footer),
        )
}

/// The phase to show, or `None` when there is no import to follow.
fn current_phase(state: &State) -> Option<Phase> {
    if state.importing.is_some() {
        return Some(Phase::Step(state.import_step.clone()));
    }
    match &state.import_run {
        Some((_, Some(error))) => Some(Phase::Failed(error.clone())),
        Some((_, None)) => Some(Phase::Running(state.import_progress)),
        None => None,
    }
}

/// The hero band's still field, ink theme and headline copy for a phase.
fn hero_copy(phase: &Phase, source: ImportSource) -> (FieldKind, RampTheme, String, String) {
    let copy = |key: &str| text(key).to_owned();
    match phase {
        Phase::Step(ImportStep::Choose) => (
            FieldKind::Card,
            RampTheme::Lilac,
            copy("desktop-import-choose-title"),
            copy("desktop-import-choose-subtitle"),
        ),
        Phase::Step(ImportStep::Input { .. }) => {
            let help = match source {
                ImportSource::LastFm => copy("desktop-import-lastfm-help"),
                ImportSource::File => copy("desktop-import-hint"),
                _ => copy("desktop-import-detail"),
            };
            (
                FieldKind::Arcs,
                RampTheme::Coral,
                source.name().to_owned(),
                help,
            )
        }
        Phase::Step(ImportStep::Review { lists }) => {
            let subtitle = if lists.len() > 1 {
                "desktop-import-review-multi-subtitle"
            } else {
                "desktop-import-review-subtitle"
            };
            (
                FieldKind::Blobs,
                RampTheme::Lime,
                copy("desktop-import-review-title"),
                copy(subtitle),
            )
        }
        Phase::Running(_) => (
            FieldKind::Rings,
            RampTheme::Lilac,
            copy("desktop-import-running"),
            copy("desktop-import-wait"),
        ),
        Phase::Failed(error) => (
            FieldKind::SubtleGlows,
            RampTheme::Coral,
            copy("desktop-import-failed"),
            error.clone(),
        ),
        Phase::Step(ImportStep::Done { created, .. }) => {
            let total: usize = created.iter().map(|(_, _, count)| *count).sum();
            let songs = localized!("common-songs", count = total);
            let summary = localized!(
                "desktop-import-done-summary",
                playlists = created.len(),
                songs = songs
            );
            (
                FieldKind::Fan,
                RampTheme::Lime,
                copy("desktop-import-done-title"),
                summary,
            )
        }
    }
}

/// The accent ink that goes with a ramp theme.
fn ink_of(theme: RampTheme) -> u32 {
    match theme {
        RampTheme::Lilac => LILAC,
        RampTheme::Coral => CORAL,
        RampTheme::Lime => LIME,
    }
}

/// Wraps `view` so a click returns focus to the root and dispatches `Clicked { id }`.
fn press(view: Div, id: impl Into<String>, cx: &mut Cx<'_>) -> Stateful<Div> {
    let id = id.into();
    let click = id.clone();
    view.id(id)
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| {
            app.root_focus.focus(window, cx);
            app.dispatch(UiAction::Clicked { id: click.clone() }, cx);
        }))
}

/// A 40px charcoal round icon button.
fn round_button(icon: &'static str, id: &str, cx: &mut Cx<'_>) -> Stateful<Div> {
    let view = div()
        .size(px(40.))
        .rounded_full()
        .bg(rgb(0x2a2a2a))
        .flex()
        .items_center()
        .justify_center()
        .hover(|s| s.bg(rgb(0x3a3a3a)))
        .child(glyph(icon, 18., INK));
    press(view, id, cx)
}

/// Back, the four step dots and close, which stay in place while the steps change.
fn top_bar(step: usize, ink: u32, back: bool, closing: &str, cx: &mut Cx<'_>) -> Div {
    let left = if back {
        round_button("chevron-left", "import-back", cx).into_any_element()
    } else {
        div().size(px(40.)).into_any_element()
    };
    let dots = (0..4).fold(div().flex().items_center().gap_1p5(), |row, index| {
        row.child(step_dot(index, step, ink))
    });
    div()
        .h(px(56.))
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .child(left)
        .child(dots)
        .child(round_button("close", closing, cx))
}

/// One step dot: the current step is a pill, past steps are dimmed, future steps are grey.
fn step_dot(index: usize, step: usize, ink: u32) -> Div {
    if index == step {
        div().w(px(24.)).h(px(6.)).rounded_full().bg(rgb(ink))
    } else if index < step {
        div().size(px(6.)).rounded_full().bg(rgb(ink)).opacity(0.5)
    } else {
        div().size(px(6.)).rounded_full().bg(rgb(0x3a3a3a))
    }
}

/// The still hero band: a frozen spectral field behind the phase's headline and subtitle.
fn hero(phone: bool, field: FieldKind, theme: RampTheme, title: String, subtitle: String) -> Div {
    let size = if phone { 26. } else { 36. };
    div()
        .relative()
        .w_full()
        .h(px(if phone { 150. } else { 184. }))
        .mt_2()
        .rounded(px(20.))
        .overflow_hidden()
        .bg(rgb(0x120f1c))
        .child(still_art(
            ThermalSpec::new(field, theme, 100, false),
            px(20.),
        ))
        .child(
            div()
                .absolute()
                .inset_0()
                .p_6()
                .flex()
                .flex_col()
                .justify_end()
                .gap_1p5()
                .child(
                    div()
                        .font_family("Archivo Black")
                        .text_size(px(size))
                        .line_height(px(size * 1.1))
                        .text_color(rgb(ink_of(theme)))
                        .child(title),
                )
                .child(
                    div()
                        .max_w(px(520.))
                        .text_size(px(14.))
                        .text_color(rgba(MUTED))
                        .child(subtitle),
                ),
        )
}

/// The scrollable middle: the current step's controls, or the run's progress and result.
fn step_body(
    app: &mut SurcoApp,
    phase: &Phase,
    filter: &str,
    phone: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let content = match phase {
        Phase::Step(ImportStep::Choose) => choose_body(app, filter, phone, window, cx),
        Phase::Step(ImportStep::Input { reading, error }) => {
            input_body(app, *reading, error.clone(), phone, window, cx)
        }
        Phase::Step(ImportStep::Review { lists }) => review_body(lists, cx),
        Phase::Step(ImportStep::Done {
            created, missed, ..
        }) => done_body(created, missed),
        Phase::Running(progress) => running_body(*progress),
        Phase::Failed(_) => div(),
    };
    div()
        .id("import-body")
        .overflow_y_scroll()
        .flex_1()
        .min_h_0()
        .pt_6()
        .flex()
        .flex_col()
        .gap_4()
        .child(content)
}

/// Step 1: the search pill and the grid of platforms it filters.
fn choose_body(
    app: &mut SurcoApp,
    filter: &str,
    phone: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let search = div()
        .h(px(48.))
        .px_4()
        .rounded_full()
        .bg(rgb(0x2a2a2a))
        .flex()
        .items_center()
        .gap_3()
        .child(glyph("search", 18., 0x9a9a9a))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(15.))
                .text_color(rgb(INK))
                .child(
                    input(
                        app,
                        "import-filter",
                        filter,
                        "desktop-import-search-placeholder",
                        window,
                        cx,
                    )
                    .appearance(false),
                ),
        );
    column()
        .child(search)
        .child(platform_grid(filter, phone, cx))
}

/// The platform tiles matching `filter`, in rows of two on phones and three on desktop.
fn platform_grid(filter: &str, phone: bool, cx: &mut Cx<'_>) -> Div {
    let platforms: Vec<ImportSource> = ImportSource::available()
        .into_iter()
        .filter(|source| source.matches_query(filter))
        .collect();
    if platforms.is_empty() {
        return div()
            .py_8()
            .flex()
            .justify_center()
            .text_color(rgba(MUTED))
            .child(text("desktop-import-no-platforms"));
    }
    let columns = if phone { 2 } else { 3 };
    let mut grid = div().flex().flex_col().gap_3();
    for (row, chunk) in platforms.chunks(columns).enumerate() {
        let mut line = div().flex().gap_3();
        for (col, &source) in chunk.iter().enumerate() {
            line = line.child(platform_tile(source, row * columns + col, cx));
        }
        for _ in chunk.len()..columns {
            line = line.child(div().flex_1());
        }
        grid = grid.child(line);
    }
    grid
}

/// A platform tile: a tinted glyph disc above the platform's name, picking it on click.
fn platform_tile(source: ImportSource, index: usize, cx: &mut Cx<'_>) -> AnyElement {
    let disc = match brand(source) {
        // A platform shows its own mark in its own colour, as the apps themselves do.
        Some((mark, color)) => div()
            .size(px(40.))
            .flex()
            .items_center()
            .child(bundled_glyph(mark, 34., color)),
        None => {
            let ink = [LILAC, CORAL, LIME][index % 3];
            div()
                .size(px(40.))
                .rounded_full()
                .bg(rgba((ink << 8) | 0x2e))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph("menu-folder", 20., ink))
        }
    };
    let tile = div()
        .flex_1()
        .min_w_0()
        .h(px(112.))
        .p(px(16.))
        .rounded(px(16.))
        .bg(rgb(TILE))
        .hover(|s| s.bg(rgb(TILE_HOVER)))
        .flex()
        .flex_col()
        .justify_between()
        .cursor_pointer()
        .child(disc)
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(16.))
                .text_color(rgb(INK))
                .child(source.name()),
        );
    press(tile, format!("import-source:{}", source.slug()), cx).into_any_element()
}

/// A platform's own mark and brand colour; a file has none.
fn brand(source: ImportSource) -> Option<(&'static str, u32)> {
    Some(match source {
        ImportSource::Spotify => ("brand-spotify", 0x1ed760),
        ImportSource::Apple => ("brand-applemusic", 0xfa2d48),
        ImportSource::YouTube => ("brand-youtubemusic", 0xff0033),
        ImportSource::Deezer => ("brand-deezer", 0xa238ff),
        ImportSource::LastFm => ("brand-lastdotfm", 0xd51007),
        ImportSource::File => return None,
    })
}

/// Step 2: the numbered how-to and the field (link, Last.fm user, or the file picker).
fn input_body(
    app: &mut SurcoApp,
    reading: bool,
    error: Option<String>,
    phone: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    let state = &app.bridge.state;
    let source = state.import_source;
    let link = state.importing.clone().unwrap_or_default();
    let typed_key = state.import_lastfm_key.clone();
    let needs_key = source == ImportSource::LastFm && !state.has_saved_lastfm_key();
    let unknown = state.import_unknown;

    let mut view = column();
    match source {
        ImportSource::File => {
            let label = if reading {
                "desktop-import-reading-source"
            } else {
                "desktop-import-file-button"
            };
            view = view
                .child(numbered_step(1, text("desktop-import-file-help-exportify")))
                .child(numbered_step(2, text("desktop-import-file-help-tmm")))
                .child(pill(
                    "import-pick-file",
                    text(label),
                    true,
                    !reading,
                    phone,
                    cx,
                ));
        }
        ImportSource::LastFm => {
            view = view.child(link_field(
                app,
                "import-link",
                &link,
                "desktop-import-lastfm-placeholder",
                true,
                window,
                cx,
            ));
            if needs_key {
                view = view
                    .child(link_field(
                        app,
                        "import-lastfm-key",
                        &typed_key,
                        "desktop-import-lastfm-key-placeholder",
                        false,
                        window,
                        cx,
                    ))
                    .child(hint(text("desktop-import-lastfm-key-help")));
            }
        }
        _ => {
            let slug = source.slug();
            let copy = if source == ImportSource::Deezer {
                "desktop-import-help-deezer".to_owned()
            } else {
                format!("desktop-import-step-copy-{slug}")
            };
            let placeholder = format!("desktop-import-placeholder-{slug}");
            view = view
                .child(numbered_step(
                    1,
                    localized!("desktop-import-step-open", app = source.name()),
                ))
                .child(numbered_step(2, text(&copy)))
                .child(numbered_step(3, text("desktop-import-step-paste")))
                .child(link_field(
                    app,
                    "import-link",
                    &link,
                    &placeholder,
                    true,
                    window,
                    cx,
                ));
        }
    }
    if let Some(error) = error {
        view = view.child(banner(error));
    } else if unknown {
        view = view.child(banner(text("state-import-unknown-link")));
    }
    view
}

/// A big rounded field around an input, with a paste pill when `paste` is set.
fn link_field(
    app: &mut SurcoApp,
    id: &'static str,
    value: &str,
    placeholder: &str,
    paste: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Div {
    div()
        .h(px(56.))
        .px_4()
        .rounded(px(16.))
        .bg(rgb(0x2a2a2a))
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(16.))
                .text_color(rgb(INK))
                .child(input(app, id, value, placeholder, window, cx).appearance(false)),
        )
        .when(paste, |view| view.child(paste_pill(cx)))
}

/// The "paste" pill that fills the link field from the clipboard.
fn paste_pill(cx: &mut Cx<'_>) -> Stateful<Div> {
    div()
        .id("import-paste")
        .h(px(36.))
        .px_3p5()
        .rounded_full()
        .bg(rgba(0xffffff1f))
        .hover(|s| s.bg(rgba(0xffffff33)))
        .flex()
        .items_center()
        .cursor_pointer()
        .font_weight(FontWeight::BOLD)
        .text_size(px(13.))
        .text_color(rgb(INK))
        .child(text("mobile-paste"))
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::PasteRequested {
                    id: "import-link".into(),
                },
                cx,
            );
        }))
}

/// A coral disc with its number, then the instruction beside it.
fn numbered_step(number: usize, label: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .size(px(28.))
                .flex_shrink_0()
                .rounded_full()
                .bg(rgb(CORAL))
                .flex()
                .items_center()
                .justify_center()
                .font_family("Archivo Black")
                .text_size(px(14.))
                .text_color(rgb(0x000000))
                .child(number.to_string()),
        )
        .child(div().text_size(px(15.)).text_color(rgb(INK)).child(label))
}

/// A muted caption under a field.
fn hint(label: impl IntoElement) -> Div {
    div()
        .text_size(px(13.))
        .text_color(rgba(MUTED))
        .child(label)
}

/// A coral message in a soft coral box.
fn banner(message: impl IntoElement) -> Div {
    div()
        .p_3()
        .rounded(px(12.))
        .bg(rgba(0xf9949826))
        .text_size(px(14.))
        .text_color(rgb(CORAL))
        .child(message)
}

/// Step 3: every playlist read, numbered, with a check for the ones kept on.
fn review_body(lists: &[PendingList], cx: &mut Cx<'_>) -> Div {
    let mut col = column().gap_1();
    for (index, list) in lists.iter().enumerate() {
        let check = div()
            .size(px(26.))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center();
        let check = if list.selected {
            check.bg(rgb(LIME)).child(glyph("check", 16., 0x000000))
        } else {
            check.border_2().border_color(rgb(0x5a5a5a))
        };
        let row = list_row(
            (index + 1).to_string(),
            LIME,
            list.name.clone(),
            list.song_count(),
            check,
        );
        col = col.child(press(row, format!("import-toggle:{index}"), cx));
    }
    col
}

/// A playlist row: its number, name and song count, then whatever trails it.
fn list_row(
    number: String,
    ink: u32,
    name: String,
    count: usize,
    trailing: impl IntoElement,
) -> Div {
    div()
        .h(px(64.))
        .px_3()
        .rounded(px(12.))
        .flex()
        .items_center()
        .gap_3()
        .hover(|s| s.bg(rgb(TILE)))
        .child(
            div()
                .w(px(28.))
                .font_family("Archivo Black")
                .text_size(px(18.))
                .text_color(rgb(ink))
                .child(number),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(15.))
                        .text_color(rgb(INK))
                        .truncate()
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgba(MUTED))
                        .child(localized!("common-songs", count = count)),
                ),
        )
        .child(trailing)
}

/// The progress: a large done count over a gradient bar, or a plain reading line before any count.
fn running_body(progress: Option<(usize, usize)>) -> Div {
    match progress {
        Some((done, of)) => column()
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(
                        div()
                            .font_family("Archivo Black")
                            .text_size(px(72.))
                            .text_color(rgb(LILAC))
                            .child(done.to_string()),
                    )
                    .child(
                        div()
                            .font_family("Archivo Black")
                            .text_size(px(28.))
                            .text_color(rgba(MUTED))
                            .child(format!(" / {of}")),
                    ),
            )
            .child(progress_bar(done as f32 / of.max(1) as f32))
            .child(hint(localized!(
                "desktop-import-searching",
                done = done,
                of = of
            ))),
        None => column()
            .child(progress_bar(0.))
            .child(hint(text("desktop-import-reading"))),
    }
}

/// A rounded bar filled to `fraction` with the lilac-to-lime gradient.
fn progress_bar(fraction: f32) -> Div {
    div()
        .h(px(10.))
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(0x2e2e2e))
        .child(
            div()
                .h_full()
                .w(relative(fraction.clamp(0., 1.)))
                .rounded_full()
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(rgb(LILAC), 0.),
                    linear_color_stop(rgb(LIME), 1.),
                )),
        )
}

/// Step 4 (done): the playlists made, then any songs that were not found.
fn done_body(created: &[(u64, String, usize)], missed: &[String]) -> Div {
    let songs: usize = created.iter().map(|(_, _, count)| count).sum();
    let mut view = column().w_full().gap_4().child(
        div()
            .flex()
            .gap_3()
            .child(stat(
                songs,
                LIME,
                localized!("desktop-import-imported-label", count = songs),
            ))
            .when(!missed.is_empty(), |row| {
                row.child(stat(missed.len(), CORAL, text("desktop-import-missed-label")))
            }),
    );
    let mut lists = column().gap_1();
    for (index, (_, name, count)) in created.iter().enumerate() {
        lists = lists.child(list_row(
            (index + 1).to_string(),
            LIME,
            name.clone(),
            *count,
            div(),
        ));
    }
    view = view.child(lists);
    if missed.is_empty() {
        return view;
    }
    let mut card = div()
        .w_full()
        .p(px(16.))
        .rounded(px(16.))
        .bg(rgb(TILE))
        .flex()
        .flex_col()
        .gap_3()
        .child(
            column()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().size(px(8.)).rounded_full().bg(rgb(CORAL)))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(15.))
                                .text_color(rgb(INK))
                                .child(localized!(
                                    "desktop-import-missed-count",
                                    count = missed.len()
                                )),
                        ),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgba(MUTED))
                        .child(text("desktop-import-missed-hint")),
                ),
        );
    let mut rows = column().gap_1();
    for song in missed.iter().take(MISSED_SHOWN) {
        rows = rows.child(missed_row(song));
    }
    card = card.child(rows);
    if missed.len() > MISSED_SHOWN {
        card = card.child(
            div()
                .pl(px(48.))
                .text_size(px(13.))
                .text_color(rgba(MUTED))
                .child(localized!(
                    "desktop-import-missed-more",
                    count = missed.len() - MISSED_SHOWN
                )),
        );
    }
    view.child(card)
}

/// The songs a result lists by name before it says how many more there are.
const MISSED_SHOWN: usize = 50;

/// A big number over what it counts, on a tile.
fn stat(value: usize, ink: u32, label: impl IntoElement) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .p(px(16.))
        .rounded(px(16.))
        .bg(rgb(TILE))
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .font_family("Archivo Black")
                .text_size(px(32.))
                .line_height(px(36.))
                .text_color(rgb(ink))
                .child(value.to_string()),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(rgba(MUTED))
                .child(label),
        )
}

/// A song that was not found, as "Artist — Title": its title over its artists, by a blank cover.
fn missed_row(song: &str) -> Div {
    let (artist, title) = song
        .split_once(" — ")
        .map_or(("", song), |(artist, title)| (artist, title));
    div()
        .h(px(48.))
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .size(px(36.))
                .flex_shrink_0()
                .rounded(px(6.))
                .bg(rgb(TILE_HOVER))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph("music-notes", 16., 0x8a8a8a)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(INK))
                        .truncate()
                        .child(title.to_owned()),
                )
                .when(!artist.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgba(MUTED))
                            .truncate()
                            .child(artist.to_owned()),
                    )
                }),
        )
}

/// The songs of every playlist kept on for import.
fn selected_song_count(lists: &[PendingList]) -> usize {
    lists
        .iter()
        .filter(|list| list.selected)
        .map(PendingList::song_count)
        .sum()
}

/// The pill row under the body: the next step, or the way out of a run.
fn footer(
    phase: &Phase,
    source: ImportSource,
    link: &str,
    missing_key: bool,
    phone: bool,
    cx: &mut Cx<'_>,
) -> Div {
    let pills: Vec<AnyElement> = match phase {
        Phase::Step(ImportStep::Choose) => vec![],
        Phase::Step(ImportStep::Input { reading, .. }) if source != ImportSource::File => {
            let enabled = !*reading && !link.trim().is_empty() && !missing_key;
            let label = if *reading {
                "desktop-import-reading-source"
            } else {
                "desktop-import-continue"
            };
            vec![pill("import-go", text(label), true, enabled, phone, cx)]
        }
        Phase::Step(ImportStep::Input { .. }) => vec![],
        Phase::Step(ImportStep::Review { lists }) => {
            let songs = selected_song_count(lists);
            vec![pill(
                "import-start",
                localized!("desktop-import-start", count = songs),
                true,
                songs > 0,
                phone,
                cx,
            )]
        }
        Phase::Running(_) => vec![pill(
            "import-hide",
            text("desktop-import-hide"),
            false,
            true,
            phone,
            cx,
        )],
        Phase::Failed(_) => vec![
            pill("import-hide", text("common-close"), false, true, phone, cx),
            pill("import-retry", text("common-retry"), true, true, phone, cx),
        ],
        Phase::Step(ImportStep::Done {
            created,
            missed,
            copied,
        }) => {
            let mut pills = Vec::new();
            if !missed.is_empty() {
                let label = if *copied {
                    "desktop-import-copied"
                } else {
                    "desktop-copy-list"
                };
                pills.push(pill(
                    "import-missed-copy",
                    text(label),
                    false,
                    true,
                    phone,
                    cx,
                ));
            }
            if !created.is_empty() {
                pills.push(pill(
                    "import-open-result",
                    text("desktop-import-open-playlist"),
                    true,
                    true,
                    phone,
                    cx,
                ));
            }
            pills
        }
    };
    div()
        .flex_shrink_0()
        .pt_4()
        .flex()
        .gap_3()
        .when(!phone, |row| row.justify_end())
        .children(pills)
}

/// A pill button: white when primary, charcoal otherwise; dimmed and inert when disabled.
fn pill(
    id: &str,
    label: impl IntoElement,
    primary: bool,
    enabled: bool,
    phone: bool,
    cx: &mut Cx<'_>,
) -> AnyElement {
    let (bg, fg) = if primary {
        (INK, 0x000000)
    } else {
        (0x2a2a2a, INK)
    };
    let view = div()
        .h(px(if phone { 52. } else { 48. }))
        .px(px(28.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .font_weight(FontWeight::BOLD)
        .text_size(px(15.))
        .when(phone, |view| view.w_full())
        .when(!enabled, |view| view.opacity(0.4))
        .child(label);
    if enabled {
        press(view, id, cx).into_any_element()
    } else {
        view.into_any_element()
    }
}
