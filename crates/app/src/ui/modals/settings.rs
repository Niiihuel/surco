//! Spotify-grade desktop Settings page with real pill switches, select dropdowns,
//! audio output management, scrobbling accounts, updates, and storage controls.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use surco_engine::{
    scrobble::Service,
    sponsorblock::CATEGORIES,
    state::{
        equalizer_preset, Autostart, Catalog, Language, LibraryView, Loudness, Quality,
        SettingsPart, Sort, Updating, VideoQuality, CROSSFADE_MAX, EQUALIZER_DB, EQUALIZER_PRESETS,
    },
    update::Note,
};

use super::{
    equalizer::{gain_fraction, BAND_HZ},
    *,
};

const SETTINGS_QUERY: &str = "settings-query";

// One settings row: its lowercase search text (label and description, or its section heading) and element.
pub(super) struct Row {
    search: String,
    pub(super) element: AnyElement,
}

struct Section {
    heading: String,
    rows: Vec<Row>,
}

// Open state of the header filter, plus the blur listener that collapses it when left empty.
#[derive(Default)]
struct SearchField {
    expanded: Cell<bool>,
    since: Cell<Option<Instant>>,
    blur: RefCell<Option<Subscription>>,
}

impl SearchField {
    fn toggle(&self, expanded: bool) {
        self.expanded.set(expanded);
        self.since.set(Some(Instant::now()));
    }
}

pub(super) fn render(app: &mut SurcoApp, window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let part = match app.bridge.state.page {
        Page::SettingsPart(part) => Some(part),
        _ => None,
    };
    let phone = crate::ui::mobile_layout();
    // A phone sub-page has no search field, so nothing typed earlier may filter it.
    let query = if phone && part.is_some() {
        String::new()
    } else {
        app.input_value(SETTINGS_QUERY, cx)
    };
    // The phone's home lists the categories until something is searched.
    let categories = phone && part.is_none() && query.trim().is_empty();
    let header = match part {
        Some(part) if phone => {
            back_header("settings-back", part_label(part), cx).into_any_element()
        }
        _ => {
            let search = search_field(app, &query, window, cx);
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .text_2xl()
                        .font_weight(FontWeight::BOLD)
                        .child(text("common-settings")),
                )
                .child(search)
                .into_any_element()
        }
    };
    let sections = if categories {
        Vec::new()
    } else {
        sections(app, part, window, cx)
    };

    let mut body = div().flex().flex_col().gap_6();
    let mut shown = 0;
    for section in sections {
        let texts: Vec<String> = section.rows.iter().map(|row| row.search.clone()).collect();
        let visible = filter_rows(&section.heading, &texts, &query);
        if visible.is_empty() {
            continue;
        }
        let mut view = settings_section(section.heading);
        for (index, row) in section.rows.into_iter().enumerate() {
            if visible.contains(&index) {
                view = view.child(row.element);
            }
        }
        body = body.child(view);
        shown += 1;
    }
    if categories {
        body = body.child(category_list(cx));
    } else if shown == 0 {
        body = body.child(
            div()
                .w_full()
                .py_8()
                .text_center()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .child(text("common-no-results")),
        );
    }

    div()
        .w_full()
        .max_w(px(900.))
        .mx_auto()
        .p_8()
        .flex()
        .flex_col()
        .gap_6()
        .child(header)
        .child(body)
}

// Phone header of a page opened from a list: a 48px back chevron, then the title at 24px bold.
fn back_header(id: &'static str, label: &'static str, cx: &mut Cx<'_>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            Button::new(id)
                .text()
                .size(px(crate::ui::mobile::TOUCH_TARGET))
                .p_0()
                .rounded_full()
                .accessibility_label(text("common-back"))
                .child(glyph("chevron-left", 20., TEXT_PRIMARY))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: "back".into() }, cx);
                })),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(24.))
                .font_weight(FontWeight::BOLD)
                .child(label),
        )
}

// The phone's settings home, in Spotify's order: a row per part that opens its own page.
const PHONE_CATEGORIES: [(SettingsPart, &str); 8] = [
    (SettingsPart::Display, "display"),
    (SettingsPart::Playback, "play"),
    (SettingsPart::Audio, "equalizer"),
    (SettingsPart::Library, "library"),
    (SettingsPart::Devices, "connect-device"),
    (SettingsPart::Connected, "listen"),
    (SettingsPart::Storage, "download"),
    (SettingsPart::About, "info"),
];

fn category_list(cx: &mut Cx<'_>) -> Div {
    div()
        .flex()
        .flex_col()
        .children(PHONE_CATEGORIES.into_iter().map(|(part, icon)| {
            let id = format!("settings-part:{}", part.slug());
            div()
                .id(SharedString::from(id.clone()))
                .h(px(64.))
                .flex()
                .items_center()
                .gap_4()
                .cursor_pointer()
                .child(glyph(icon, 24., TEXT_SECONDARY).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_base()
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(part_label(part)),
                )
                .child(glyph("chevron-right", 16., TEXT_SECONDARY).flex_shrink_0())
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: id.clone() }, cx);
                }))
        }))
}

// Visible row indices of a section: a matching heading keeps every row, otherwise only matching rows.
// Empty means the section is hidden.
fn filter_rows(heading: &str, rows: &[String], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() || heading.to_lowercase().contains(&query) {
        return (0..rows.len()).collect();
    }
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.to_lowercase().contains(&query))
        .map(|(index, _)| index)
        .collect()
}

#[cfg(test)]
mod filter_tests {
    use super::filter_rows;

    fn rows() -> Vec<String> {
        vec![
            "Autoplay Keep playing".into(),
            "Crossfade Fade between songs".into(),
        ]
    }

    #[test]
    fn heading_match_keeps_all_rows() {
        assert_eq!(filter_rows("Playback", &rows(), "PLAYBACK"), vec![0, 1]);
    }

    #[test]
    fn row_match_keeps_only_matching_rows() {
        assert_eq!(filter_rows("Playback", &rows(), " fade "), vec![1]);
    }

    #[test]
    fn no_match_hides_the_section() {
        assert!(filter_rows("Playback", &rows(), "equalizer").is_empty());
    }

    #[test]
    fn empty_query_keeps_everything() {
        assert_eq!(filter_rows("Playback", &rows(), "  "), vec![0, 1]);
    }
}

// Every settings section in Spotify desktop's order. `part` limits it to one SettingsPart page.
fn sections(
    app: &mut SurcoApp,
    part: Option<SettingsPart>,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Vec<Section> {
    let want = |item: SettingsPart| part.is_none_or(|part| part == item);
    let state = &app.bridge.state;
    let settings = state.settings;
    let motion = settings.reduce_motion;
    let mut sections = Vec::new();
    let phone = crate::ui::mobile_layout();

    if want(SettingsPart::Display) {
        sections.push(section(
            text("common-language"),
            vec![choice_row(
                state,
                "setting:language",
                text("common-language-detail"),
                true,
                cx,
            )],
        ));
    }

    if want(SettingsPart::Playback) {
        sections.push(section(
            text("desktop-autoplay"),
            vec![toggle_row(
                "setting:autoplay",
                "desktop-autoplay",
                "desktop-autoplay-detail",
                settings.autoplay,
                motion,
                window,
                cx,
            )],
        ));
        sections.push(section(
            text("desktop-catalog"),
            vec![choice_row(
                state,
                "setting:catalog",
                text("desktop-catalog-detail"),
                true,
                cx,
            )],
        ));
    }

    if want(SettingsPart::Audio) {
        sections.push(section(
            text("common-settings-audio-quality"),
            vec![choice_row(
                state,
                "setting:quality",
                text("desktop-quality-footer"),
                true,
                cx,
            )],
        ));
        let canvas = spotify_switch(
            "setting:clips",
            "setting:clips".into(),
            settings.clips,
            motion,
            window,
            cx,
        );
        sections.push(section(
            text("common-settings-videos"),
            vec![
                labeled("Canvas", text("desktop-canvas-detail"), canvas),
                choice_row(
                    state,
                    "setting:video-quality",
                    text("common-settings-video-quality-detail"),
                    true,
                    cx,
                ),
            ],
        ));
    }

    if want(SettingsPart::Library) {
        let compact = settings.library_view == LibraryView::Compact;
        let switch = spotify_switch(
            "library-view",
            if compact {
                "library-view:list"
            } else {
                "library-view:compact"
            }
            .into(),
            compact,
            motion,
            window,
            cx,
        );
        sections.push(section(
            text("common-library"),
            vec![
                labeled(text("desktop-compact-library"), "", switch),
                choice_row(state, "library-sort", text("desktop-sort-by"), true, cx),
                choice_row(state, "library-view", text("desktop-view-as"), true, cx),
                labeled(
                    text("common-import"),
                    text("desktop-import-hint"),
                    secondary("import-open", text("desktop-import-settings"), false, cx),
                ),
            ],
        ));
    }

    if want(SettingsPart::Display) {
        let npv = spotify_switch(
            "setting:npv-on-play",
            "setting:npv-on-play".into(),
            settings.npv_on_play,
            motion,
            window,
            cx,
        );
        sections.push(section(
            text("common-settings-display-heading"),
            // The phone has no side panels or desktop notifications to set.
            [
                (!phone).then(|| labeled(text("desktop-npv-on-play"), "", npv)),
                (!phone).then(|| {
                    toggle_row(
                        "setting:track-notifications",
                        "desktop-track-notifications",
                        "",
                        settings.track_notifications,
                        motion,
                        window,
                        cx,
                    )
                }),
                Some(toggle_row(
                    "setting:motion",
                    "desktop-reduce-motion",
                    "desktop-reduce-motion-detail",
                    settings.reduce_motion,
                    motion,
                    window,
                    cx,
                )),
                (!phone).then(|| {
                    toggle_row(
                        "setting:library-panel",
                        "desktop-show-library-setting",
                        "desktop-show-library-detail",
                        state.library_open,
                        motion,
                        window,
                        cx,
                    )
                }),
                (!phone).then(|| {
                    toggle_row(
                        "setting:player-panel",
                        "desktop-now-playing",
                        "desktop-show-now-playing-detail",
                        state.panel_open,
                        motion,
                        window,
                        cx,
                    )
                }),
                Some(if crate::ui::mobile_layout() {
                    // The button would repeat the label and squeeze it: the row itself opens.
                    nav_row(
                        "onboarding-taste",
                        text("common-onboarding-genres"),
                        text("common-onboarding-genres-detail"),
                        cx,
                    )
                } else {
                    labeled(
                        text("common-onboarding-genres"),
                        text("common-onboarding-genres-detail"),
                        secondary(
                            "onboarding-taste",
                            text("common-onboarding-genres"),
                            false,
                            cx,
                        ),
                    )
                }),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ));
    }

    if want(SettingsPart::Playback) {
        let heading = part_label(SettingsPart::Playback);
        let mut rows = vec![labeled(
            text("desktop-crossfade"),
            text("desktop-crossfade-detail"),
            crossfade_adjust(
                "setting:crossfade",
                if settings.crossfade == 0.0 {
                    text("desktop-crossfade-off").into()
                } else {
                    format!("{:.0} s", settings.crossfade)
                },
                settings.crossfade,
                0.0,
                CROSSFADE_MAX,
                1.0,
                cx,
            ),
        )];
        rows.push(toggle_row(
            "setting:skip-silence",
            "common-skip-silence",
            "common-skip-silence-detail",
            settings.skip_silence,
            motion,
            window,
            cx,
        ));
        rows.push(toggle_row(
            "setting:sponsorblock",
            "common-sponsorblock-title",
            "common-sponsorblock-detail",
            settings.sponsorblock != 0,
            motion,
            window,
            cx,
        ));
        if settings.sponsorblock != 0 {
            rows.push(plain(
                heading,
                sponsorblock_chips(settings.sponsorblock, cx),
            ));
        }
        rows.push(toggle_row(
            "setting:normalize",
            "desktop-normalize",
            "desktop-normalize-detail",
            settings.normalize,
            motion,
            window,
            cx,
        ));
        // Disabled without normalization: show the current value, dimmed and not clickable.
        rows.push(choice_row(
            state,
            "setting:loudness",
            text("desktop-loudness-detail"),
            settings.normalize,
            cx,
        ));
        rows.push(toggle_row(
            "setting:mono",
            "desktop-mono",
            "desktop-mono-detail",
            settings.mono,
            motion,
            window,
            cx,
        ));
        let preset = equalizer_preset(state.equalizer);
        let mut preset_row = choice_row(
            state,
            "equalizer-preset",
            preset.map_or(text("desktop-equalizer-custom"), |(_, name)| name),
            true,
            cx,
        );
        // Also findable by the other language's word for it.
        preset_row.search.push_str(" equalizer ecualizador");
        rows.push(preset_row);
        let mut graph = plain(
            heading,
            equalizer_graph(state.equalizer.bands_db, window, cx),
        );
        graph.search.push_str(" equalizer ecualizador");
        rows.push(graph);
        sections.push(section(heading, rows));
    }

    if want(SettingsPart::Devices) {
        let heading = text("desktop-audio-output");
        sections.push(section(heading, vec![plain(heading, outputs(state, cx))]));
        let heading = text("desktop-handoff");
        sections.push(section(
            heading,
            vec![
                plain(heading, detail(text("desktop-handoff-about"))),
                plain(
                    heading,
                    row()
                        .child(secondary(
                            "account-handoff",
                            text("desktop-handoff"),
                            false,
                            cx,
                        ))
                        .child(secondary("together", text("common-together"), false, cx)),
                ),
            ],
        ));
    }

    if want(SettingsPart::Connected) {
        sections.push(section(text("common-scrobble"), scrobbling(state, cx)));
    }

    if want(SettingsPart::Display) && !phone {
        sections.push(section(
            text("desktop-startup-window"),
            vec![
                choice_row(state, "setting:autostart", "", true, cx),
                toggle_row(
                    "setting:close-minimizes",
                    "desktop-close-minimizes",
                    "",
                    settings.close_minimizes,
                    motion,
                    window,
                    cx,
                ),
            ],
        ));
    }

    if want(SettingsPart::Storage) {
        let size = state.saved_bytes as f64 / (1024.0 * 1024.0);
        sections.push(section(
            part_label(SettingsPart::Storage),
            vec![
                labeled(
                    text("common-downloads"),
                    &format!("{size:.1} MiB"),
                    secondary(
                        "downloads-clear",
                        text("desktop-delete-downloads"),
                        state.saved.is_empty(),
                        cx,
                    ),
                ),
                labeled(
                    text("desktop-clear-recent"),
                    text("desktop-clear-recent-settings-detail"),
                    secondary(
                        "recent-clear",
                        text("desktop-clear-recent"),
                        state.collection.recent.is_empty(),
                        cx,
                    ),
                ),
            ],
        ));
    }

    if want(SettingsPart::About) {
        let heading = part_label(SettingsPart::About);
        sections.push(section(
            heading,
            updates(state, cx)
                .into_iter()
                .map(|element| plain(heading, element))
                .collect(),
        ));
    }

    sections
}

fn section(heading: &str, rows: Vec<Row>) -> Section {
    Section {
        heading: heading.to_owned(),
        rows,
    }
}

// A row searched by its label and description, as `setting_row` lays them out.
fn labeled(label: &str, description: &str, control: impl IntoElement) -> Row {
    Row {
        search: format!("{label} {description}").to_lowercase(),
        element: setting_row(label.to_owned(), description.to_owned(), control).into_any_element(),
    }
}

// A row that is searched by the section heading instead of its own text.
fn plain(heading: &str, element: impl IntoElement) -> Row {
    Row {
        search: heading.to_lowercase(),
        element: element.into_any_element(),
    }
}

// Spotify settings section: flat column, 16px bold heading, 8px gaps.
fn settings_section(heading: impl Into<SharedString>) -> Div {
    div().flex().flex_col().gap_2().child(
        div()
            .pb_2()
            .text_base()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_PRIMARY))
            .child(heading.into()),
    )
}

// Spotify grid `2fr 1fr; gap 24px` row: label cell grows, control cell is a third.
fn setting_row(
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    let description = description.into();
    // The phone keeps the control on the right of the words, never under them: a 48px row, label 16px.
    let phone = crate::ui::mobile_layout();
    div()
        .w_full()
        .flex()
        .items_center()
        .when(phone, |d| {
            d.min_h(px(crate::ui::mobile::TOUCH_TARGET)).py_2().gap_4()
        })
        .when(!phone, |d| d.min_h(px(40.)).py(px(2.)).gap_6())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(if phone {
                    div()
                        .text_base()
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(label.into())
                } else {
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(label.into())
                })
                .when(!description.is_empty(), |d| {
                    d.child(if phone {
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT_SECONDARY))
                            .child(description)
                    } else {
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .child(description)
                    })
                }),
        )
        .child(
            // At least a third of the row, as Spotify's; a wider control (a long button) takes
            // its room from the words, which wrap, instead of spilling over them.
            div()
                .when(!phone, |d| d.min_w(relative(0.3333)))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .items_center()
                .child(control),
        )
}

// Spotify switch: 42x24 track, 20px knob that slides over 100ms when the value changes.
// `key` names the element and its animation state; `action` is the click it dispatches.
fn spotify_switch(
    key: &'static str,
    action: String,
    enabled: bool,
    reduce_motion: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    // Last drawn value and its change time: first render has no change, so no slide.
    let state = window.use_keyed_state(SharedString::from(format!("switch:{key}")), cx, |_, _| {
        Rc::new(Cell::new((enabled, None::<Instant>)))
    });
    let cell = state.read(cx).clone();
    let (seen, mut since) = cell.get();
    if seen != enabled {
        since = Some(Instant::now());
        cell.set((enabled, since));
    }
    let t = match since {
        Some(start) if !reduce_motion => {
            (start.elapsed().as_secs_f32() / encore::MOTION_SHORTEST_2.as_secs_f32()).min(1.)
        }
        _ => 1.,
    };
    if t < 1. {
        window.request_animation_frame();
    }
    let eased = 1. - (1. - t).powi(3);
    let (from, to) = if enabled { (2., 20.) } else { (20., 2.) };
    let knob = from + (to - from) * eased;

    let (track, hover) = if enabled {
        (ACCENT, ACCENT_HOVER)
    } else {
        (0x535353, 0xB3B3B3)
    };
    div()
        .id(key)
        .relative()
        .w(px(42.))
        .h(px(24.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(track))
        .hover(|s| s.bg(rgb(hover)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(px(knob))
                .size(px(20.))
                .rounded_full()
                .bg(rgb(TEXT_PRIMARY)),
        )
}

// Spotify filter chip: 32px pill, white when selected, translucent otherwise.
fn chip(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let id = id.into();
    let action = id.to_string();
    div()
        .id(id)
        .h(px(32.))
        .px_3()
        .flex()
        .items_center()
        .rounded_full()
        .text_sm()
        .cursor_pointer()
        .bg(if selected {
            rgb(TEXT_PRIMARY)
        } else {
            rgba(encore::BACKGROUND_TINTED_BASE)
        })
        .text_color(if selected {
            rgb(BG_CANVAS)
        } else {
            rgb(TEXT_PRIMARY)
        })
        .when(!selected, |d| {
            d.hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
        })
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .child(label.into())
}

// Spotify select look without the dropdown, for a disabled select showing its current value.
fn select_static(label: impl Into<SharedString>) -> Div {
    div()
        .min_w(px(160.))
        .h(px(32.))
        .px(px(12.))
        .gap_2()
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(CONTROL_RADIUS))
        .bg(rgb(0x333333))
        .text_sm()
        .text_color(rgb(TEXT_SECONDARY))
        .child(div().min_w_0().child(label.into()))
        .child(
            glyph("caret-right", 12., 0xA7A7A7)
                .with_transformation(Transformation::rotate(radians(std::f32::consts::FRAC_PI_2))),
        )
}

// Spotify select: 32px dark control showing the current option, with a chevron and a checked popup menu.
fn select(
    id: &'static str,
    options: Vec<(String, SharedString, bool)>,
    cx: &mut Cx<'_>,
) -> impl IntoElement {
    let current = current_label(&options);
    let button = Button::new(id)
        .ghost()
        .h(px(32.))
        .min_w(px(if crate::ui::mobile_layout() {
            128.
        } else {
            160.
        }))
        .px(px(12.))
        .gap_2()
        .rounded(px(CONTROL_RADIUS))
        .bg(rgb(0x333333))
        // Ghost already sets the hover style (theme secondary_hover = #2A2A2A); a second one panics.
        .text_color(rgb(TEXT_SECONDARY))
        .justify_between()
        .accessibility_label(current.clone())
        .child(div().min_w_0().text_sm().child(current))
        .child(
            glyph("caret-right", 12., 0xA7A7A7)
                .with_transformation(Transformation::rotate(radians(std::f32::consts::FRAC_PI_2))),
        );
    let items = options
        .into_iter()
        .map(|(action, label, selected)| {
            crate::ui::menu::Item::new(label, move |app, cx| {
                app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
            })
            .checked(selected)
        })
        .collect();
    crate::ui::menu::dropdown(id, button, 200., items, None, cx)
}

// The label of the selected option. Only the equalizer can match none of its choices: hand-tuned bands are its custom curve.
fn current_label(options: &[(String, SharedString, bool)]) -> SharedString {
    options
        .iter()
        .find(|(_, _, selected)| *selected)
        .map(|(_, label, _)| label.clone())
        .unwrap_or_else(|| text("desktop-equalizer-custom").into())
}

// A select's options: action id, label, and whether it is the current one.
type Options = Vec<(String, SharedString, bool)>;

// The options of a select and the row label they sit under: the one source for the dropdown and the phone sheet.
fn choices(state: &State, id: &str) -> Option<(&'static str, Options)> {
    let settings = state.settings;
    Some(match id {
        "setting:language" => (
            text("common-language"),
            Language::ALL
                .into_iter()
                .map(|language| {
                    (
                        format!("setting:language:{}", language.tag()),
                        language.name().into(),
                        settings.language.unwrap_or_else(Language::system) == language,
                    )
                })
                .collect(),
        ),
        "library-sort" => (
            text("desktop-sort"),
            Sort::ALL
                .into_iter()
                .map(|sort| {
                    (
                        format!("library-sort:{}", sort.slug()),
                        sort.label().into(),
                        settings.library_sort == sort,
                    )
                })
                .collect(),
        ),
        "library-view" => (
            text("desktop-view"),
            LibraryView::ALL
                .into_iter()
                .map(|view| {
                    (
                        format!("library-view:{}", view.slug()),
                        view.label().into(),
                        settings.library_view == view,
                    )
                })
                .collect(),
        ),
        "setting:quality" => (
            text("common-settings-streaming"),
            Quality::ALL
                .into_iter()
                .map(|(quality, key, label)| {
                    (
                        format!("setting:quality:{key}"),
                        label.text().into(),
                        settings.quality == quality,
                    )
                })
                .collect(),
        ),
        "setting:catalog" => (
            text("desktop-catalog"),
            Catalog::ALL
                .into_iter()
                .map(|(catalog, key)| {
                    (
                        format!("setting:catalog:{key}"),
                        catalog.label().into(),
                        settings.catalog == catalog,
                    )
                })
                .collect(),
        ),
        "setting:video-quality" => (
            text("common-settings-video-quality"),
            VideoQuality::ALL
                .into_iter()
                .map(|(quality, slug, label)| {
                    (
                        format!("setting:video-quality:{slug}"),
                        label.text().into(),
                        settings.video_quality == quality,
                    )
                })
                .collect(),
        ),
        "setting:loudness" => (
            text("desktop-loudness"),
            Loudness::ALL
                .into_iter()
                .map(|loudness| {
                    (
                        format!("setting:loudness:{}", loudness.slug()),
                        loudness.label().into(),
                        settings.loudness == loudness,
                    )
                })
                .collect(),
        ),
        "equalizer-preset" => {
            let preset = equalizer_preset(state.equalizer);
            (
                text("common-equalizer"),
                EQUALIZER_PRESETS
                    .into_iter()
                    .map(|(id, label, _)| {
                        (
                            format!("equalizer-preset:{id}"),
                            label.text().into(),
                            preset.is_some_and(|(selected, _)| selected == id),
                        )
                    })
                    .collect(),
            )
        }
        "setting:autostart" => (
            text("desktop-autostart"),
            Autostart::ALL
                .into_iter()
                .map(|autostart| {
                    (
                        format!("setting:autostart:{}", autostart.slug()),
                        autostart.label().into(),
                        settings.autostart == autostart,
                    )
                })
                .collect(),
        ),
        _ => return None,
    })
}

// The phone's row that opens a page of its own: its words across, a chevron at the end.
fn nav_row(id: &'static str, label: &str, description: &str, cx: &mut Cx<'_>) -> Row {
    let row = div()
        .id(id)
        .w_full()
        .min_h(px(crate::ui::mobile::TOUCH_TARGET))
        .py_2()
        .flex()
        .items_center()
        .gap_4()
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_base().text_color(rgb(TEXT_PRIMARY)).child(label.to_owned()))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(description.to_owned()),
                ),
        )
        .child(glyph("chevron-right", 16., TEXT_SECONDARY).flex_shrink_0())
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }));
    Row {
        search: format!("{label} {description}").to_lowercase(),
        element: row.into_any_element(),
    }
}

// A choice setting: a dropdown on the desktop; on the phone a row that shows its value and opens the choice sheet.
// A disabled one shows its value dimmed and does not open.
fn choice_row(
    state: &State,
    id: &'static str,
    description: &str,
    enabled: bool,
    cx: &mut Cx<'_>,
) -> Row {
    let (label, options) = choices(state, id).unwrap_or(("", Vec::new()));
    let current = current_label(&options);
    if crate::ui::mobile_layout() {
        let mut row = div()
            .id(id)
            .w_full()
            .min_h(px(crate::ui::mobile::TOUCH_TARGET))
            .py_2()
            .flex()
            .items_center()
            .gap_4()
            .when(!enabled, |d| d.opacity(0.4))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_base().text_color(rgb(TEXT_PRIMARY)).child(label))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT_SECONDARY))
                            .child(current),
                    ),
            )
            .child(glyph("chevron-right", 16., TEXT_SECONDARY).flex_shrink_0());
        if enabled {
            row = row
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: format!("settings-choice:{id}"),
                        },
                        cx,
                    );
                }));
        }
        return Row {
            search: format!("{label} {description}").to_lowercase(),
            element: row.into_any_element(),
        };
    }
    let control = if enabled {
        select(id, options, cx).into_any_element()
    } else {
        div()
            .opacity(0.4)
            .child(select_static(current))
            .into_any_element()
    };
    labeled(label, description, control)
}

// The phone's choice sheet: the row's label, then one touch row per option with a check on the chosen one.
pub(super) fn choice_sheet_body(state: &State, id: &str, cx: &mut Cx<'_>) -> Option<Div> {
    let (label, options) = choices(state, id)?;
    Some(
        div()
            .px_4()
            .pb_2()
            .flex()
            .flex_col()
            .child(title(label))
            .children(options.into_iter().map(|(action, option, selected)| {
                div()
                    .id(SharedString::from(action.clone()))
                    .h(px(crate::ui::mobile::TOUCH_TARGET))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .cursor_pointer()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_base()
                            .text_color(rgb(TEXT_PRIMARY))
                            .child(option),
                    )
                    .when(selected, |d| d.child(glyph("check", 20., ACCENT)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                    }))
            })),
    )
}

// Spotify Encore secondary pill: 32px, 1px grey border, bold 14px label; disabled rows do not click.
fn secondary(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    disabled: bool,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let id = id.into();
    let action = id.to_string();
    div()
        .id(id)
        .h(px(32.))
        .px(px(15.))
        .flex()
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(rgb(encore::ESSENTIAL_SUBDUED))
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(TEXT_PRIMARY))
        .when(disabled, |d| d.opacity(0.4))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.border_color(rgb(TEXT_PRIMARY)))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
                }))
        })
        .child(label.into())
}

fn part_label(part: SettingsPart) -> &'static str {
    text(&format!("common-settings-{}", part.slug()))
}

// Header filter: a 32px circle that opens to a 240px field (the width eases over MOTION_BASE).
// The query lives in the `settings-query` input, so re-rendering never resets what was typed.
fn search_field(
    app: &mut SurcoApp,
    query: &str,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> impl IntoElement {
    let motion = app.bridge.state.settings.reduce_motion;
    let input = app.text_input(
        SETTINGS_QUERY,
        query,
        text("desktop-settings-search"),
        window,
        cx,
    );
    let field = window
        .use_keyed_state(
            "settings-search",
            cx,
            |_, _| Rc::new(SearchField::default()),
        )
        .read(cx)
        .clone();
    let expanded = field.expanded.get();
    let focus = input.read(cx).focus_handle(cx);
    if field.blur.borrow().is_none() {
        let state = field.clone();
        let subscription = cx.on_focus_out(&focus, window, move |app, _, _, cx| {
            if app.input_value(SETTINGS_QUERY, cx).is_empty() {
                state.toggle(false);
            }
            cx.notify();
        });
        *field.blur.borrow_mut() = Some(subscription);
    }

    let t = match field.since.get() {
        Some(start) if !motion => {
            (start.elapsed().as_secs_f32() / encore::MOTION_BASE.as_secs_f32()).min(1.)
        }
        _ => 1.,
    };
    if t < 1. {
        window.request_animation_frame();
    }
    let eased = 1. - (1. - t).powi(3);
    let open = if expanded { eased } else { 1. - eased };

    let mut bar = div()
        .id("settings-search")
        .group("settings-search")
        .relative()
        .h(px(32.))
        .w(px(32. + 208. * open))
        .flex_shrink_0()
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(px(16. - 12. * open));
    if expanded {
        bar = bar.bg(rgba(0xFFFFFF1A));
    } else {
        let open_field = field.clone();
        let open_focus = focus.clone();
        bar = bar
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0xFFFFFF1A)))
            .on_click(cx.listener(move |_, _, window, cx| {
                open_field.toggle(true);
                open_focus.focus(window, cx);
                cx.notify();
            }));
    }
    bar = bar.child(div().pl(px(8.)).flex_shrink_0().child(glyph(
        "search",
        16.,
        if expanded {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        },
    )));
    if expanded {
        bar = bar.child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(8.))
                .pr_2()
                .child(Input::new(&input).appearance(false)),
        );
        if !query.is_empty() {
            let clear = input.clone();
            bar = bar.child(
                div()
                    .id("settings-search-clear")
                    .flex_shrink_0()
                    .size(px(24.))
                    .mr(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xFFFFFF1A)))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        clear.update(cx, |input, cx| input.set_value("", window, cx));
                        cx.notify();
                    }))
                    .child(glyph("close", 16., TEXT_SECONDARY)),
            );
        }
    }
    bar
}

pub(super) fn toggle_row(
    id: &'static str,
    label: &str,
    explanation: &str,
    enabled: bool,
    reduce_motion: bool,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> Row {
    let switch = spotify_switch(id, id.into(), enabled, reduce_motion, window, cx);
    labeled(text(label), text(explanation), switch)
}

// Sponsorblock category chips, shown under the toggle while it is on.
fn sponsorblock_chips(mask: u8, cx: &mut Cx<'_>) -> Div {
    row().gap_2().children(
        CATEGORIES
            .into_iter()
            .enumerate()
            .map(|(bit, (key, label))| {
                let selected = mask & (1 << bit) != 0;
                chip(
                    format!("setting:sponsorblock:{key}"),
                    text(label),
                    selected,
                    cx,
                )
            }),
    )
}

// Crossfade stepper: 32px circular ghost buttons around a 14px value (same actions as `adjust`).
fn crossfade_adjust(
    id: &str,
    label: impl Into<SharedString>,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    cx: &mut Cx<'_>,
) -> Div {
    let fraction = |target: f32| (target - min) / (max - min);
    row()
        .child(
            slider_step(id, "down", "−", fraction(value - step), value <= min, cx)
                .size(px(32.))
                .p_0()
                .rounded_full(),
        )
        .child(
            div()
                .min_w(px(64.))
                .text_center()
                .text_sm()
                .text_color(rgb(TEXT_SECONDARY))
                .child(label.into()),
        )
        .child(
            slider_step(id, "up", "+", fraction(value + step), value >= max, cx)
                .size(px(32.))
                .p_0()
                .rounded_full(),
        )
}

// Plot bounds from the canvas, and the column a press started in (kept while the mouse is dragged).
#[derive(Default)]
struct EqualizerGraph {
    bounds: Cell<Option<Bounds<Pixels>>>,
    drag: Cell<Option<usize>>,
}

// Spotify equalizer graph: 200px plot with dB labels in a 50px gutter, one column per band, and a reset pill.
// Pressing a column sets its gain; dragging keeps setting the column where the press started.
fn equalizer_graph(bands: [f32; 10], window: &mut Window, cx: &mut Cx<'_>) -> Div {
    let graph = window
        .use_keyed_state("settings-equalizer-graph", cx, |_, _| {
            Rc::new(EqualizerGraph::default())
        })
        .read(cx)
        .clone();
    let (capture, down, moving) = (graph.clone(), graph.clone(), graph.clone());

    let mut columns = div().flex().size_full();
    for db in bands {
        // Handle height in the 200px plot; the bar runs from the handle to the centre line.
        let handle = (1. - gain_fraction(db)) * 200.;
        let (top, height) = (handle.min(100.), (handle - 100.).abs());
        columns = columns.child(
            div()
                .relative()
                .flex_1()
                .h_full()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .left(relative(0.5))
                        .ml(px(-0.5))
                        .w(px(1.))
                        .bg(rgba(0xFFFFFF1A)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(top))
                        .h(px(height))
                        .left(relative(0.5))
                        .ml(px(-2.))
                        .w(px(4.))
                        .bg(rgb(ACCENT)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(handle - 6.))
                        .left(relative(0.5))
                        .ml(px(-6.))
                        .size(px(12.))
                        .rounded_full()
                        .bg(rgb(TEXT_PRIMARY)),
                ),
        );
    }

    let plot = div()
        .relative()
        .size_full()
        .child(
            canvas(
                move |bounds, _, _| capture.bounds.set(Some(bounds)),
                |_, (), _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .top(px(99.5))
                .w_full()
                .h(px(1.))
                .bg(rgba(0xFFFFFF1A)),
        )
        .child(columns)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                let Some(bounds) = down.bounds.get() else {
                    return;
                };
                let column = plot_column(bounds, event.position);
                down.drag.set(Some(column));
                set_band(app, bounds, event.position, column, cx);
            }),
        )
        .on_mouse_move(cx.listener(move |app, event: &MouseMoveEvent, _, cx| {
            if !event.dragging() {
                moving.drag.set(None);
                return;
            }
            let (Some(column), Some(bounds)) = (moving.drag.get(), moving.bounds.get()) else {
                return;
            };
            set_band(app, bounds, event.position, column, cx);
        }));

    let label = |db: String| {
        div()
            .absolute()
            .left_0()
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_SECONDARY))
            .child(db)
    };
    let hz_labels = BAND_HZ.into_iter().map(|hz| {
        let name = if hz >= 1000 {
            format!("{}kHz", hz / 1000)
        } else {
            format!("{hz}Hz")
        };
        div()
            .flex_1()
            .text_center()
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_SECONDARY))
            .child(name)
    });
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(200.))
                        .pl(px(50.))
                        .child(label(format!("+{EQUALIZER_DB:.0}dB")).top_0())
                        .child(label(format!("-{EQUALIZER_DB:.0}dB")).bottom_0())
                        .child(plot),
                )
                .child(div().flex().mt_4().pl(px(50.)).children(hz_labels)),
        )
        .child(row().justify_end().child(secondary(
            "equalizer-reset",
            text("desktop-equalizer-reset"),
            false,
            cx,
        )))
}

// Column under `position`, from the plot bounds (10 equal columns).
fn plot_column(bounds: Bounds<Pixels>, position: Point<Pixels>) -> usize {
    ((position.x - bounds.left()).as_f32() / bounds.size.width.as_f32() * 10.).clamp(0., 9.)
        as usize
}

// Dispatches the band's gain for the mouse height within the plot (top is +max, bottom is -max).
fn set_band(
    app: &mut SurcoApp,
    bounds: Bounds<Pixels>,
    position: Point<Pixels>,
    column: usize,
    cx: &mut Cx<'_>,
) {
    let fraction =
        (1. - (position.y - bounds.top()).as_f32() / bounds.size.height.as_f32()).clamp(0., 1.);
    app.dispatch(
        UiAction::SliderChanged {
            id: format!("equalizer:{column}"),
            fraction,
            committed: true,
        },
        cx,
    );
}

pub(super) fn outputs(state: &State, cx: &mut Cx<'_>) -> Div {
    let mut list = div().flex().flex_col().gap_2().child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(detail(text("desktop-output-device-detail"))),
            )
            .child(
                secondary(
                    "setting:outputs-refresh",
                    text("desktop-refresh-outputs"),
                    state.outputs_loading,
                    cx,
                )
                .flex_shrink_0(),
            ),
    );

    if state.outputs_loading {
        list = list.child(detail(text("desktop-outputs-searching")));
    }
    if let Some(error) = &state.outputs_error {
        list = list.child(detail(localized!(
            "desktop-outputs-error",
            error = error.as_str()
        )));
    }
    if let Some(note) = &state.output_notice {
        list = list.child(detail(note.clone()));
    }
    if state.outputs.is_empty() && !state.outputs_loading && state.outputs_error.is_none() {
        list = list.child(detail(text("desktop-outputs-none")));
    }

    let mut choices = div().flex().flex_col().gap_1().child(output_row(
        "setting:output:",
        text("desktop-system-output"),
        state.output.is_none(),
        cx,
    ));
    for device in &state.outputs {
        let label = if device.is_default {
            localized!("desktop-output-default", name = device.name.as_str())
        } else {
            device.name.clone()
        };
        let selected = state.output.as_deref() == Some(device.id.as_str());
        choices = choices.child(output_row(
            format!("setting:output:{}", device.id),
            label,
            selected,
            cx,
        ));
    }
    list.child(choices)
}

// Spotify device row: 40px, 6px radius, translucent hover, check mark on the selected device.
fn output_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &mut Cx<'_>,
) -> Stateful<Div> {
    let id = id.into();
    let action = id.to_string();
    div()
        .id(id)
        .w_full()
        .h(px(if crate::ui::mobile_layout() {
            crate::ui::mobile::TOUCH_TARGET
        } else {
            40.
        }))
        .px_3()
        .rounded(px(encore::RADIUS_LG))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .text_sm()
        .text_color(if selected {
            rgb(ACCENT)
        } else {
            rgb(TEXT_PRIMARY)
        })
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx);
        }))
        .gap_2()
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
        .when(selected, |d| d.child(glyph("added-circle", 16., ACCENT)))
}

// Connected apps rows under the heading: the footer, one row per service, and any error.
// Signing in opens `scrobble_dialog`, so the page itself holds no text fields.
fn scrobbling(state: &State, cx: &mut Cx<'_>) -> Vec<Row> {
    let heading = text("common-scrobble");
    let mut rows = vec![plain(heading, detail(text("common-scrobble-footer")))];
    for (name, id, account, help) in [
        (
            "Last.fm",
            "lastfm",
            state
                .scrobbling
                .lastfm
                .as_ref()
                .map(|a| (a.user.clone(), a.waiting.len())),
            "common-scrobble-lastfm-detail",
        ),
        (
            "ListenBrainz",
            "listenbrainz",
            state
                .scrobbling
                .listenbrainz
                .as_ref()
                .map(|a| (a.user.clone(), a.waiting.len())),
            "common-scrobble-listenbrainz-detail",
        ),
    ] {
        let (description, control) = match account {
            Some((user, count)) => {
                let status = if count == 0 {
                    localized!("common-scrobble-signed", user = user)
                } else {
                    localized!("common-scrobble-signed-waiting", user = user, count = count)
                };
                (
                    status,
                    secondary(
                        format!("scrobble:{id}-out"),
                        text("common-scrobble-sign-out"),
                        false,
                        cx,
                    )
                    .into_any_element(),
                )
            }
            None => (
                text(help).to_owned(),
                secondary(
                    format!("scrobble-open:{id}"),
                    text("common-scrobble-connect"),
                    false,
                    cx,
                )
                .into_any_element(),
            ),
        };
        rows.push(labeled(name, &description, control));
    }
    rows.extend(state.scrobble_form.error.as_ref().map(|error| {
        plain(
            heading,
            detail(format!("{}: {error}", text("common-scrobble-failed"))),
        )
    }));
    rows
}

// Sign-in dialog for one service: its help, the fields to type, and cancel or connect.
pub(super) fn scrobble_dialog(
    app: &mut SurcoApp,
    service: Service,
    window: &mut Window,
    cx: &mut Cx<'_>,
) -> impl IntoElement {
    let form = app.bridge.state.scrobble_form.clone();
    let (name, id, help, fields) = match service {
        Service::LastFm => (
            "Last.fm",
            "lastfm",
            "common-scrobble-lastfm-detail",
            vec![
                (
                    "scrobble-key",
                    form.key.as_str(),
                    "common-scrobble-key",
                    false,
                ),
                (
                    "scrobble-secret",
                    form.secret.as_str(),
                    "common-scrobble-secret",
                    true,
                ),
                (
                    "scrobble-user",
                    form.user.as_str(),
                    "common-scrobble-user",
                    false,
                ),
                (
                    "scrobble-password",
                    form.password.as_str(),
                    "common-scrobble-password",
                    true,
                ),
            ],
        ),
        Service::ListenBrainz => (
            "ListenBrainz",
            "listenbrainz",
            "common-scrobble-listenbrainz-detail",
            vec![(
                "scrobble-token",
                form.token.as_str(),
                "common-scrobble-token",
                true,
            )],
        ),
    };
    let missing = fields
        .iter()
        .any(|(_, value, _, _)| value.trim().is_empty());
    let mut dialog = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .child(name),
        )
        .child(detail(text(help)));
    for (field, value, label, secret) in fields {
        let entity = app.text_input(field, value, text(label), window, cx);
        if secret {
            entity.update(cx, |state, cx| state.set_masked(true, window, cx));
        }
        dialog = dialog
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(TEXT_SECONDARY))
                    .child(text(label)),
            )
            .child(
                div()
                    .h(px(40.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(rgba(encore::BACKGROUND_TINTED_BASE))
                    .child(Input::new(&entity).appearance(false)),
            );
    }
    let busy = form.busy == Some(service);
    dialog
        .child(
            row()
                .gap_2()
                .justify_end()
                .child(secondary(
                    "scrobble-dismiss",
                    text("common-cancel"),
                    false,
                    cx,
                ))
                .child(
                    primary_button(
                        format!("scrobble:{id}"),
                        text(if busy {
                            "common-scrobble-connecting"
                        } else {
                            "common-scrobble-connect"
                        }),
                        cx,
                    )
                    .disabled(missing || form.busy.is_some()),
                ),
        )
        .children(
            form.error
                .map(|error| detail(format!("{}: {error}", text("common-scrobble-failed")))),
        )
}

// Update rows under the About heading: the version line, then any release notes and update actions.
fn updates(state: &State, cx: &mut Cx<'_>) -> Vec<AnyElement> {
    let mut rows = vec![setting_row(
        format!("Surco {}", env!("CARGO_PKG_VERSION")),
        text("desktop-licenses-detail"),
        secondary("patches", text("common-patches"), false, cx),
    )
    .into_any_element()];
    let Some(release) = &state.update else {
        return rows;
    };
    rows.push(
        div()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(ACCENT))
            .child(localized!(
                "desktop-update-toast",
                version = release.version.as_str()
            ))
            .into_any_element(),
    );
    rows.extend(
        release
            .notes
            .iter()
            .map(|note| render_note(note, cx).into_any_element()),
    );
    match &state.updating {
        Updating::Idle => {}
        Updating::Fetching(fraction) => {
            rows.push(detail(text("desktop-downloading")).into_any_element());
            rows.push(meter(*fraction).into_any_element());
            return rows;
        }
        Updating::Ready => {
            rows.push(
                detail(localized!(
                    "desktop-update-ready",
                    version = release.version.as_str()
                ))
                .into_any_element(),
            );
            rows.push(
                row()
                    .child(primary_button(
                        "update-restart",
                        text("desktop-restart-now"),
                        cx,
                    ))
                    .into_any_element(),
            );
            return rows;
        }
        Updating::Failed(error) => {
            rows.push(
                detail(localized!(
                    "desktop-update-failed-why",
                    why = error.as_str()
                ))
                .into_any_element(),
            );
        }
    }
    let install = match &release.program {
        Some(_) => primary_button("update-get", text("desktop-update"), cx),
        None => url_button("update-release", text("desktop-download"), &release.page),
    };
    rows.push(
        row()
            .child(install)
            .child(url_button(
                "update-page",
                text("desktop-see-release"),
                &release.page,
            ))
            .into_any_element(),
    );
    rows
}

pub(super) fn notes(state: &State, cx: &mut Cx<'_>) -> Div {
    let header = if crate::ui::mobile_layout() {
        back_header("mobile-patches-back", text("common-patches"), cx)
    } else {
        title(text("common-patches"))
    };
    let mut page = div()
        .w_full()
        .max_w(px(860.))
        .mx_auto()
        .flex()
        .flex_col()
        .gap_4()
        .child(header)
        .child(detail(text("common-patches-detail")));
    match &state.patches {
        Some(Ok(patches)) => {
            for patch in patches {
                let heading = if patch.date.is_empty() {
                    patch.version.clone()
                } else {
                    format!("{} · {}", patch.version, patch.date)
                };
                page = page.child(
                    settings_section(heading)
                        .children(patch.notes.iter().map(|note| render_note(note, cx))),
                );
            }
            page
        }
        Some(Err(error)) => page.child(detail(error.clone())).child(button(
            "patches-retry",
            text("common-retry"),
            cx,
        )),
        None => page.child(detail(text("desktop-update-moment"))),
    }
}

pub(super) fn render_note(note: &Note, _cx: &mut Cx<'_>) -> Div {
    match note {
        Note::Text(markdown) => note_blocks(markdown).iter().enumerate().fold(
            div().flex().flex_col().gap_2(),
            |column, (index, block)| {
                column.child(match block {
                    Block::Heading(heading) => div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT_PRIMARY))
                        .when(index > 0, |d| d.pt_2())
                        .child(heading.clone()),
                    Block::Bullet(item) => div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(14.))
                                .text_color(rgb(TEXT_SECONDARY))
                                .child("•"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(14.))
                                .text_color(rgb(TEXT_SECONDARY))
                                .child(item.clone()),
                        ),
                    Block::Paragraph(paragraph) => div()
                        .text_size(px(14.))
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(paragraph.clone()),
                })
            },
        ),
        Note::Picture(url) => row().child(url_button(url, text("desktop-see-release"), url)),
        Note::Video(url) => row().child(url_button(url, text("common-watch-video"), url)),
    }
}

#[derive(Debug, PartialEq)]
enum Block {
    Heading(String),
    Bullet(String),
    Paragraph(String),
}

// The Markdown subset release notes use: `#` headings, `- ` / `* ` bullets that indented lines
// continue, and paragraphs whose consecutive lines join with spaces. Backticks and `**` are dropped.
fn note_blocks(markdown: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    // The previous line was text (not a heading or a blank), so the next line may continue it.
    let mut open = false;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            open = false;
            continue;
        }
        let indented = line.starts_with(char::is_whitespace);
        let heading = trimmed.starts_with('#');
        let bullet = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "));
        let content = if heading {
            trimmed.trim_start_matches('#').trim()
        } else {
            bullet.unwrap_or(trimmed)
        };
        let body = content.replace("**", "").replace('`', "");
        let continues = open
            && !heading
            && bullet.is_none()
            && match blocks.last() {
                Some(Block::Paragraph(_)) => true,
                Some(Block::Bullet(_)) => indented,
                _ => false,
            };
        if continues {
            if let Some(Block::Paragraph(s) | Block::Bullet(s)) = blocks.last_mut() {
                s.push(' ');
                s.push_str(&body);
            }
        } else {
            blocks.push(if heading {
                Block::Heading(body)
            } else if bullet.is_some() {
                Block::Bullet(body)
            } else {
                Block::Paragraph(body)
            });
        }
        open = !heading;
    }
    blocks
}

#[cfg(test)]
mod note_tests {
    use super::{note_blocks, Block};

    #[test]
    fn release_notes_become_headings_bullets_and_paragraphs() {
        let notes = "### Added\n\n- Scan a handoff code with the phone's camera: Android opens\n  Google's code scanner and iOS a full-screen scanner.\n- A new dialog `**now**` opens.\n\nThanks all.\nSee you.";
        assert_eq!(
            note_blocks(notes),
            vec![
                Block::Heading("Added".into()),
                Block::Bullet("Scan a handoff code with the phone's camera: Android opens Google's code scanner and iOS a full-screen scanner.".into()),
                Block::Bullet("A new dialog now opens.".into()),
                Block::Paragraph("Thanks all. See you.".into()),
            ]
        );
    }
}

pub(super) fn url_button(id: &str, label: &str, url: &str) -> Button {
    let url = url.to_owned();
    Button::new(id.to_owned())
        .small()
        .ghost()
        .label(label.to_owned())
        .on_click(move |_, _, cx| cx.open_url(&url))
}
