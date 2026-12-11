use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, OnceLock},
    time::Instant,
};

use gpui_kit::{
    base::{ElementExt, POPUP_PRIORITY},
    component::{input::Input, scroll::ScrollableElement, Placement},
    prelude::*,
    *,
};
use surco_engine::{
    i18n,
    state::{Entry, Filter, LibraryView, Page, Sort, State},
    UiAction,
};

use crate::host::SurcoApp;
use crate::icons::{glyph, tip_at, tooltip_surface};
use crate::theme::{
    encore, ACCENT, BG_CANVAS, BG_CONTROL, BG_ELEVATED, BG_HOVER, CONTROL_RADIUS, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

use super::modals::{localization_args, localized};
use super::{menu, pane, text};

mod model;
use model::{items, layout, playlist_item, Item};

const HEADER_ICON_SIZE: f32 = 20.;
const HEADER_BUTTON_SIZE: f32 = 36.;
const COLLAPSE_HOVER: &str = "library-collapse-hover";

pub(super) fn render(
    app: &mut SurcoApp,
    panels: &super::layout::PanelLayout,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let now = Instant::now();
    let rail_width = panels.library_width;

    if panels.library_rail {
        let create_open = app.bridge.state.create_menu_open;
        let rail_items = div().flex().flex_col().items_center().gap_1().children(
            items(&app.bridge.state, true).into_iter().map(|item| {
                let thumb = thumbnail(app, &item, 48.);
                rail_item(item, thumb, cx)
            }),
        );

        return pane()
            .w(px(rail_width))
            .flex_shrink_0()
            .items_center()
            .py_3()
            .gap_2p5()
            .child(crate::icons::icon_btn_at(
                if panels.compact_library {
                    "library-expand"
                } else {
                    "toggle-library-open"
                },
                "library",
                text("desktop-show-library"),
                gpui_kit::component::Placement::Right,
                HEADER_ICON_SIZE,
                40.,
                false,
                false,
                cx,
            ))
            .child(
                div()
                    .size(px(36.))
                    .rounded_full()
                    .bg(rgb(BG_ELEVATED))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(create_anchor(
                        "create-trigger:rail",
                        // Its tooltip waits while the menu is open.
                        if create_open {
                            create_face(HEADER_BUTTON_SIZE, HEADER_ICON_SIZE, cx).into_any_element()
                        } else {
                            crate::icons::icon_btn_at(
                                "create-menu",
                                "plus",
                                text("common-create-playlist"),
                                gpui_kit::component::Placement::Right,
                                HEADER_ICON_SIZE,
                                HEADER_BUTTON_SIZE,
                                false,
                                false,
                                cx,
                            )
                            .into_any_element()
                        },
                        window,
                        cx,
                    )),
            )
            .child(
                div()
                    .min_h_0()
                    .flex_1()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(rail_items),
            );
    }

    let wide = panels.wide_library;
    let filter = app.bridge.state.filter;
    let searching = app.bridge.state.library_searching;
    let sort = app.bridge.state.settings.library_sort;
    let view = app.bridge.state.settings.library_view;
    let menu_open = app.bridge.state.library_menu;
    let create_open = app.bridge.state.create_menu_open;
    let collection = &app.bridge.state.collection;
    let categories = [
        (
            Filter::Lists,
            "filter:lists",
            text("desktop-playlists"),
            !collection.playlists.is_empty(),
        ),
        (
            Filter::Artists,
            "filter:artists",
            text("common-artists"),
            collection
                .kept
                .iter()
                .any(|e| matches!(e, Entry::Artist(_))),
        ),
        (
            Filter::Albums,
            "filter:albums",
            text("common-albums"),
            collection.kept.iter().any(|e| matches!(e, Entry::Album(_))),
        ),
    ];
    let shown_import = !app.bridge.state.settings.import_card_dismissed;

    let mut chips = div().flex().flex_wrap().items_center().gap_2().min_w_0();
    if filter != Filter::All {
        chips = chips.child(clear_filters(cx));
    }
    for (value, id, label, has_items) in categories {
        if has_items || filter == value {
            chips = chips.child(pill_chip(id, label, filter == value, cx));
        }
    }

    let (art_size, columns) = layout(view);
    let shape = match view {
        _ if wide => Shape::WideTile,
        LibraryView::Compact | LibraryView::List => Shape::Row,
        LibraryView::CompactGrid => Shape::CompactTile,
        LibraryView::Grid => Shape::Tile,
    };
    let art_size = if wide { 150. } else { art_size };
    // A phone's search field holding the keyboard keeps its rows still: the first touch only
    // takes the keyboard away.
    let phone = super::mobile_layout();
    let search_focused = phone && app.bridge.state.focus.as_deref() == Some("library-query");
    let drag = window.use_keyed_state("library-drag", cx, |_, _| {
        Rc::new(RefCell::new(LibraryDrag::default()))
    });
    let drag = drag.read(cx).clone();
    drag.borrow_mut().enabled = !search_focused;
    let mut cards = items(&app.bridge.state, false).into_iter().map(|item| {
        let thumb = (art_size > 0.).then(|| thumbnail(app, &item, art_size));
        expanded_row(item, thumb, shape, Some((drag.clone(), None)), cx)
    });
    let rows = if wide {
        div().flex().flex_wrap().gap_6().px_4().children(cards)
    } else {
        let mut rows = div()
            .flex()
            .flex_col()
            .gap(px(if columns > 1 { 4. } else { 0. }));
        while let Some(card) = cards.next() {
            rows = rows.child(if columns == 1 {
                div().child(card)
            } else {
                div()
                    .flex()
                    .gap_1()
                    .child(card)
                    .child(cards.next().map_or_else(
                        || div().flex_1().into_any_element(),
                        IntoElement::into_any_element,
                    ))
            });
        }
        rows
    };
    let folders = folder_block(app, window, cx, drag.clone());
    let scroll = window
        .use_keyed_state("library-scroll", cx, |_, _| ScrollHandle::default())
        .read(cx)
        .clone();
    // Open, the narrow library's search reaches the sort icon: the row's width less its
    // padding, the gap, the icon and the magnifier it opens from.
    let row_width = if super::mobile_layout() {
        f32::from(window.viewport_size().width)
    } else {
        rail_width
    };
    let search = search_bar(
        app,
        SearchBar {
            click: "library-search",
            input: "library-query",
            tween: "library-search-tween",
            placeholder: text("desktop-search-library"),
            searching,
            query: app.bridge.state.library_search.clone(),
            wide,
            travel: if wide {
                156.
            } else {
                (row_width - 32. - 8. - 16. - 32.).max(156.)
            },
            fill: !wide,
            open_now: |state| state.library_searching,
        },
        window,
        cx,
    );
    let sort_trigger = sort_view(sort, view, menu_open, !(searching || wide), cx);
    let import = shown_import.then(|| {
        let card = import_card(cx);
        if phone {
            div().w_full().min_w_0().px_4().child(card)
        } else {
            card.mx_4()
        }
    });
    let hover = window.use_keyed_state("library-chrome-hover", cx, |_, _| false);
    app.set_card_hover(COLLAPSE_HOVER, !phone && !wide && *hover.read(cx), cx);
    let collapse = app.card_hover_progress(COLLAPSE_HOVER, now);

    let header = div()
        .h(px(64.))
        .flex_shrink_0()
        .px_4()
        .flex()
        .items_center()
        .when(!phone && !wide && collapse > 0., |d| {
            d.child(
                div()
                    .relative()
                    .w(px((HEADER_BUTTON_SIZE + 8.) * collapse))
                    .h(px(HEADER_BUTTON_SIZE))
                    .flex_shrink_0()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .right_0()
                            .w(px(HEADER_BUTTON_SIZE + 8.))
                            .pr_2()
                            .opacity(collapse)
                            .child(ghost_btn(
                                "toggle-library-open",
                                "library-collapse",
                                text("desktop-library-collapse"),
                                cx,
                            )),
                    ),
            )
        })
        .child(
            div()
                .min_w_0()
                .flex_1()
                .mr_2()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT_PRIMARY))
                .truncate()
                .child(text("common-library")),
        )
        .when(wide, |d| {
            d.child(create_anchor(
                "create-trigger:pill",
                create_pill(cx),
                window,
                cx,
            ))
        })
        .when(!wide && !phone, |d| {
            d.child(create_anchor(
                "create-trigger:button",
                create_button(cx, create_open),
                window,
                cx,
            ))
        })
        .when(phone, |d| {
            d.child(create_face(super::mobile::TOUCH_TARGET, 24., cx))
        })
        // A phone's library already fills the screen: nothing to widen.
        .when(!super::mobile_layout(), |d| {
            d.child(if wide {
                ghost_btn(
                    "library-expand",
                    "minimize",
                    text("desktop-library-collapse"),
                    cx,
                )
            } else {
                ghost_btn(
                    "library-expand",
                    "library-expand",
                    text("desktop-library-expand"),
                    cx,
                )
            })
        });

    // Wide: chips, search and sort share one row. Normal: chips, then the search and sort row.
    let (chip_row, search_row) = if wide {
        let row = div()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .pb_2()
            .child(chips)
            .child(div().flex_1())
            .child(search)
            .child(sort_trigger);
        (row, None)
    } else {
        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_4()
            .pb_2()
            .child(search)
            .child(sort_trigger);
        (div().px_4().pb_2().child(chips), Some(row))
    };
    pane()
        .when(wide, |d| d.flex_1().min_w_0())
        .when(!wide, |d| d.w(px(rail_width)).flex_shrink_0())
        .child(
            div()
                .id("library-chrome")
                .size_full()
                .flex()
                .flex_col()
                .when(!phone, |d| {
                    d.on_hover(cx.listener(move |_, hovered: &bool, _, cx| {
                        hover.update(cx, |show, _| *show = *hovered);
                        cx.notify();
                    }))
                })
                .child(header)
                .child(chip_row)
                .children(import)
                .children(search_row)
                .child(
                    div()
                        .id("library-scroll")
                        .min_h_0()
                        .flex_1()
                        .px_2()
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .vertical_scrollbar(&scroll)
                        .child(
                            div()
                                .relative()
                                .child(folders)
                                .child(rows)
                                .child(drag_overlay(drag.clone(), scroll, cx.weak_entity()))
                                .children(drag_ghost(&drag)),
                        )
                        .when(phone, |d| {
                            d.child(div().h(px(super::mobile::bottom_clearance(&app.bridge.state))))
                        }),
                ),
        )
}

/// An open sort menu closes before the action runs.
fn ghost_btn(
    id: &'static str,
    icon: &'static str,
    tip: &'static str,
    cx: &mut Context<SurcoApp>,
) -> AnyElement {
    tip_at(
        div()
            .id(id)
            .group(id)
            .size(px(HEADER_BUTTON_SIZE))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                if app.bridge.state.library_menu {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "library-menu-close".into(),
                        },
                        cx,
                    );
                }
                app.dispatch(UiAction::Clicked { id: id.into() }, cx);
            }))
            .child(
                glyph(icon, HEADER_ICON_SIZE, TEXT_SECONDARY)
                    .group_hover(id, |s| s.text_color(rgb(TEXT_PRIMARY))),
            ),
        format!("tip:{id}"),
        tip,
        Placement::Bottom,
    )
}

/// The round create button's face: plus glyph, lit on hover.
fn create_face(box_size: f32, icon_size: f32, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    div()
        .id("create-menu")
        .group("library-create")
        .size(px(box_size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgb(BG_ELEVATED))
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "create-menu".into(),
                },
                cx,
            );
        }))
        .child(
            glyph("plus", icon_size, TEXT_SECONDARY)
                .group_hover("library-create", |s| s.text_color(rgb(TEXT_PRIMARY))),
        )
}

/// The library's round create button, with its tooltip until the menu opens.
fn create_button(cx: &mut Context<SurcoApp>, open: bool) -> AnyElement {
    let face = create_face(HEADER_BUTTON_SIZE, HEADER_ICON_SIZE, cx);
    if open {
        return face.into_any_element();
    }
    tip_at(
        face,
        "tip:create-menu",
        text("common-create-playlist"),
        Placement::Bottom,
    )
    .into_any_element()
}

/// The wide library's "+ Crear" pill.
fn create_pill(cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    div()
        .id("create-menu")
        .h(px(32.))
        .px_4()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap_2()
        .rounded_full()
        .bg(rgb(BG_ELEVATED))
        .text_color(rgb(TEXT_PRIMARY))
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "create-menu".into(),
                },
                cx,
            );
        }))
        .child(glyph("plus", HEADER_ICON_SIZE, TEXT_PRIMARY))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .child(text("desktop-create")),
        )
}

fn clear_filters(cx: &mut Context<SurcoApp>) -> AnyElement {
    tip_at(
        div()
            .id("filter:all")
            .size(px(32.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgba(encore::BACKGROUND_TINTED_BASE))
            .cursor_pointer()
            .on_click(cx.listener(|app, _, _, cx| {
                app.dispatch(
                    UiAction::Clicked {
                        id: "filter:all".into(),
                    },
                    cx,
                );
            }))
            .child(glyph("close", 16., TEXT_PRIMARY)),
        "tip:filter:all",
        text("desktop-clear-filters"),
        Placement::Bottom,
    )
}

fn pill_chip(
    id: &'static str,
    label: &'static str,
    selected: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .h(px(32.))
        .flex()
        .items_center()
        .rounded_full()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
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
        .hover(|s| {
            s.bg(if selected {
                rgb(0xEAEAEA)
            } else {
                rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)
            })
        })
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
        .child(label)
}

/// Spotify's "Create your first playlist" style card, with Surco's icon beside its button.
/// Its background is a still frame of Wrapped's lilac arcs: painted once, free afterwards.
fn import_card(cx: &mut Context<SurcoApp>) -> Div {
    static APP_ICON: OnceLock<Arc<Image>> = OnceLock::new();
    let icon = APP_ICON
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/icon-rounded.png").to_vec(),
            ))
        })
        .clone();
    let phone = super::mobile_layout();
    let touch = super::mobile::TOUCH_TARGET;
    div()
        .relative()
        .overflow_hidden()
        .flex_shrink_0()
        .mb_4()
        .min_h(px(118.))
        .max_w(px(480.))
        .when(phone, |d| d.w_full().min_w_0())
        .p_4()
        .rounded(px(16.))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(0x24123A), 0.),
            linear_color_stop(rgb(0x0E1430), 1.),
        ))
        .child(super::modals::wrapped::still_art(
            super::modals::wrapped::ThermalSpec::new(
                super::modals::wrapped::FieldKind::Card,
                super::modals::wrapped::RampTheme::Lilac,
                100,
                false,
            ),
            px(16.),
        ))
        .child(
            div()
                .id("import-dismiss")
                .absolute()
                .top_0()
                .right_0()
                .size(px(if phone { touch } else { 40. }))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "import-dismiss".into(),
                        },
                        cx,
                    );
                }))
                .child(glyph("close", 16., TEXT_PRIMARY)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .text_sm()
                .text_color(rgb(TEXT_PRIMARY))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .pr(px(if phone { touch - 8. } else { 16. }))
                        .child(text("desktop-import-card-title")),
                )
                .child(div().pb_4().child(text("desktop-import-card-detail"))),
        )
        .child({
            let action = div()
                .id("import-open")
                .h(px(if phone { touch } else { 32. }))
                .min_w_0()
                .px_4()
                .flex()
                .items_center()
                .rounded_full()
                .bg(rgb(TEXT_PRIMARY))
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(BG_CANVAS))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0xF0F0F0)))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "import-open".into(),
                        },
                        cx,
                    );
                }))
                .child(text("desktop-import-card-cta"));
            // The icon sits beside the button, inside the card, so it never covers it.
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(action)
                .child(
                    img(icon)
                        .size(px(if phone { touch } else { 40. }))
                        .flex_shrink_0()
                        .rounded(px(12.)),
                )
        })
}

/// The create menu's trigger. It remembers its bounds on a press, so the panel opens under the
/// trigger that was pressed. A press on the trigger is not "outside", so it toggles the menu itself.
pub(crate) fn create_anchor(
    key: &'static str,
    trigger: impl IntoElement,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let own = window
        .use_keyed_state(key, cx, |_, _| Rc::new(Cell::new(Bounds::default())))
        .read(cx)
        .clone();
    let shared = create_anchor_bounds(window, cx);
    let painted = own.clone();
    div()
        .relative()
        .flex_shrink_0()
        .on_prepaint(move |rect, _, _| painted.set(rect))
        .on_mouse_down(MouseButton::Left, move |_, _, _| shared.set(own.get()))
        .child(trigger)
}

/// The bounds of the trigger the create menu opened from.
fn create_anchor_bounds(
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Rc<Cell<Bounds<Pixels>>> {
    window
        .use_keyed_state("create-anchor", cx, |_, _| {
            Rc::new(Cell::new(Bounds::default()))
        })
        .read(cx)
        .clone()
}

/// The create menu's panel, drawn in the window's top layer under its trigger. The library pane
/// clips what is drawn inside it, so the panel cannot be drawn there.
pub(crate) fn create_overlay(
    app: &SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Option<Div> {
    if !app.bridge.state.create_menu_open {
        return None;
    }
    let anchor = create_anchor_bounds(window, cx);
    let trigger = anchor.get();
    let outside = anchor.clone();
    let panel = create_panel(app, cx).on_mouse_down_out(cx.listener(
        move |app, event: &MouseDownEvent, _, cx| {
            if !outside.get().contains(&event.position) {
                app.dispatch(
                    UiAction::Clicked {
                        id: "create-menu-close".into(),
                    },
                    cx,
                );
            }
        },
    ));
    Some(
        div().absolute().inset_0().child(
            deferred(
                anchored()
                    .snap_to_window_with_margin(px(8.))
                    .attach(trigger, Anchor::BottomLeft)
                    .offset(point(px(0.), px(4.)))
                    .child(panel),
            )
            .with_priority(POPUP_PRIORITY),
        ),
    )
}

pub(crate) fn mobile_create_panel(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> Div {
    div()
        .flex()
        .flex_col()
        .px_3()
        .child(
            div()
                .px_2()
                .pb_2()
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .child(text("desktop-create")),
        )
        .children(create_rows(app, cx))
}

/// Spotify's create menu: a playlist, a mixed playlist (Beta), a separator, and a folder.
fn create_panel(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> Stateful<Div> {
    menu::surface()
        .id("create-panel")
        .w(px(360.))
        .p_1()
        .occlude()
        .children(create_rows(app, cx))
}

fn create_rows(app: &SurcoApp, cx: &mut Context<SurcoApp>) -> Vec<AnyElement> {
    vec![
        create_row(
            app,
            "create:playlist",
            "create-playlist",
            "desktop-lib-create-playlist",
            "desktop-lib-create-playlist-detail",
            false,
            cx,
        )
        .into_any_element(),
        create_row(
            app,
            "create:mixed",
            "create-mixed",
            "desktop-lib-create-mixed",
            "desktop-lib-create-mixed-detail",
            true,
            cx,
        )
        .into_any_element(),
        // Inset 16px from the panel's edge, which the panel's own 4px padding already covers.
        div()
            .mx_3()
            .my_1()
            .h(px(1.))
            .bg(rgba(0xFFFFFF1A))
            .into_any_element(),
        create_row(
            app,
            "create:folder",
            "create-folder",
            "desktop-lib-create-folder",
            "desktop-lib-create-folder-detail",
            false,
            cx,
        )
        .into_any_element(),
    ]
}

/// Linear blend of two 0xRRGGBB colours.
fn mix_rgb(from: u32, to: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let (a, b) = ((from >> shift & 0xFF) as f32, (to >> shift & 0xFF) as f32);
        (a + (b - a) * t).round() as u32
    };
    channel(16) << 16 | channel(8) << 8 | channel(0)
}

/// A create menu row. Hovering it tweens the icon from white to green and scales it up and
/// turns it 5 degrees, like Spotify's `.2s ease-in-out` on hover.
fn create_row(
    app: &SurcoApp,
    id: &'static str,
    icon: &'static str,
    title: &str,
    detail: &str,
    beta: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let p = app.card_hover_progress(id, Instant::now());
    let title = text(title);
    let detail = text(detail);
    div()
        .id(id)
        .h(px(64.))
        .flex()
        .items_center()
        .gap_3()
        .p_2()
        .rounded(px(6.))
        .hover(|s| s.bg(rgba(0xFFFFFF1A)))
        .active(|s| s.bg(rgba(0xFFFFFF26)))
        .cursor_pointer()
        .on_hover(
            cx.listener(move |app, hovered: &bool, _, cx| app.set_card_hover(id, *hovered, cx)),
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: id.into() }, cx);
        }))
        .child(
            div()
                .size(px(48.))
                .flex_shrink_0()
                .rounded_full()
                .bg(rgba(0xFFFFFF1A))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    glyph(icon, 24., mix_rgb(TEXT_PRIMARY, ACCENT, p)).with_transformation(
                        Transformation::scale(size(1. + 0.05 * p, 1. + 0.05 * p))
                            .with_rotation(radians(5f32.to_radians() * p)),
                    ),
                ),
        )
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(title)
                        .when(beta, |d| {
                            d.child(
                                div()
                                    .px_1()
                                    .py_0p5()
                                    .rounded(px(4.))
                                    .bg(rgb(ACCENT))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0x000000))
                                    .child(text("desktop-lib-beta")),
                            )
                        }),
                )
                .child(div().text_sm().text_color(rgb(0xB3B3B3)).child(detail)),
        )
}

/// The library's folders, each with its playlists under it when it is open. Renaming a folder
/// shows its name as an input, which Enter saves and Escape drops.
fn folder_block(
    app: &mut SurcoApp,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
    drag: Rc<RefCell<LibraryDrag>>,
) -> Div {
    let state = &app.bridge.state;
    let mut block = div().flex().flex_col();
    if !matches!(state.filter, Filter::All | Filter::Lists) {
        return block;
    }
    let query = state.library_search.trim().to_lowercase();
    let renaming = state.folder_rename.clone();
    let folders: Vec<(u64, String, usize, bool, Vec<Item>)> = state
        .library_folders()
        .into_iter()
        .filter(|(folder, _)| query.is_empty() || folder.name.to_lowercase().contains(&query))
        .map(|(folder, playlists)| {
            let open = state.open_folders.contains(&folder.id);
            let rows = if open {
                playlists
                    .iter()
                    .map(|playlist| {
                        let index = state
                            .collection
                            .playlists
                            .iter()
                            .position(|held| held.id == playlist.id)
                            .unwrap_or(0);
                        playlist_item(state, playlist, index)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            (folder.id, folder.name.clone(), playlists.len(), open, rows)
        })
        .collect();
    let rename_id = renaming.as_ref().map(|(id, _)| *id);
    // The rename whose input already took the focus; a new rename takes it once.
    let focused = window
        .use_keyed_state("folder-rename-focus", cx, |_, _| {
            Rc::new(Cell::new(None::<u64>))
        })
        .read(cx)
        .clone();
    if rename_id.is_none() {
        focused.set(None);
    }
    let focus_pending = rename_id.is_some_and(|id| focused.get() != Some(id));
    for (id, name, count, open, playlist_rows) in folders {
        let renaming_here = rename_id == Some(id);
        let label = if renaming_here {
            let typed = renaming
                .as_ref()
                .map(|(_, typed)| typed.clone())
                .unwrap_or_default();
            let input = app.text_input("folder-name", &typed, text("desktop-lib-name"), window, cx);
            if renaming_here && focus_pending {
                focused.set(rename_id);
                input.focus_handle(cx).focus(window, cx);
            }
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&input).appearance(false))
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_base()
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(name),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_SECONDARY))
                        .child(localized!("desktop-lib-folder-subtitle", count = count)),
                )
                .into_any_element()
        };
        let tile = div()
            .size(px(48.))
            .flex_shrink_0()
            .rounded(px(CONTROL_RADIUS))
            .bg(rgb(encore::CONTEXT_MENU_BG))
            .flex()
            .items_center()
            .justify_center()
            .child(
                svg()
                    .path("icons/folder.svg")
                    .size(px(24.))
                    .text_color(rgb(TEXT_PRIMARY)),
            );
        let row = div()
            .id(SharedString::from(format!("folder:{id}")))
            .relative()
            .flex()
            .items_center()
            .gap_3()
            .p_2()
            .min_h(px(64.))
            .rounded(px(CONTROL_RADIUS))
            .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
            .child(tile)
            .child(label)
            .child(row_bounds(
                format!("folder:{id}"),
                String::new(),
                false,
                Some(id),
                true,
                drag.clone(),
            ))
            .on_aux_click(cx.listener(move |app, event: &ClickEvent, window, cx| {
                if !event.is_right_click()
                    && !matches!(event, ClickEvent::Touch(tap) if tap.long_press)
                {
                    return;
                }
                cx.stop_propagation();
                menu::open_context(
                    app,
                    format!("folder:{id}").into(),
                    event.position(),
                    folder_menu(id),
                    window,
                    cx,
                );
            }));
        let row = if renaming_here {
            row.on_key_down(cx.listener(|app, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    app.dispatch(
                        UiAction::Clicked {
                            id: "folder-rename-cancel".into(),
                        },
                        cx,
                    );
                }
            }))
        } else {
            row.cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.dispatch(
                        UiAction::Clicked {
                            id: format!("folder-open:{id}"),
                        },
                        cx,
                    );
                }))
        };
        let mut column = div().flex().flex_col().child(row);
        if open {
            for item in playlist_rows {
                let thumb = thumbnail(app, &item, 48.);
                column = column.child(div().pl_4().child(expanded_row(
                    item,
                    Some(thumb),
                    Shape::Row,
                    Some((drag.clone(), Some(id))),
                    cx,
                )));
            }
        }
        block = block.child(column);
    }
    block
}

/// The actions of a folder's row menu, by the engine's `folder-*` ids.
fn folder_menu(id: u64) -> Vec<menu::Item> {
    vec![
        menu::Item::new(
            text("desktop-lib-rename"),
            command(format!("folder-rename:{id}")),
        )
        .icon("surco/pencil.svg"),
        menu::Item::new(
            text("desktop-lib-delete"),
            command(format!("folder-delete:{id}")),
        )
        .icon("surco/menu-delete.svg"),
    ]
}

/// Runs the engine's action `id` when the menu item is chosen.
fn command(id: String) -> impl Fn(&mut SurcoApp, &mut Context<SurcoApp>) + 'static {
    move |app: &mut SurcoApp, cx: &mut Context<SurcoApp>| {
        app.dispatch(UiAction::Clicked { id: id.clone() }, cx)
    }
}

fn noop() -> impl Fn(&mut SurcoApp, &mut Context<SurcoApp>) + 'static {
    |_: &mut SurcoApp, _: &mut Context<SurcoApp>| {}
}

/// A library playlist's menu in Spotify's order, with the engine's `pl-*` ids.
pub(crate) fn playlist_menu(state: &State, id: u64) -> Vec<menu::Item> {
    let Some(list) = state.collection.playlist(id) else {
        return Vec::new();
    };
    let pinned = state.collection.pinned.contains(&format!("playlist:{id}"));
    let downloaded =
        !list.tracks.is_empty() && list.tracks.iter().all(|track| state.is_saved(&track.id));
    let in_folder = state
        .collection
        .folders
        .iter()
        .any(|folder| folder.playlists.contains(&id));

    let mut actions = Vec::new();
    actions.push(
        menu::Item::new(
            text("desktop-lib-add-queue"),
            command(format!("pl-queue:{id}")),
        )
        .icon("surco/menu-add-queue.svg"),
    );
    let profile = menu::Item::new(
        text(if list.on_profile {
            "desktop-lib-remove-profile"
        } else {
            "desktop-lib-add-profile"
        }),
        command(format!("pl-profile:{id}")),
    )
    .icon("surco/menu-profile.svg");
    actions.push(if list.private {
        profile.disabled()
    } else {
        profile
    });
    actions.push(
        menu::Item::new(
            text("desktop-lib-edit-details"),
            command(format!("pl-edit:{id}")),
        )
        .icon("surco/pencil.svg")
        .separator_before(),
    );
    actions.push(
        menu::Item::new(
            text("desktop-lib-delete"),
            command(format!("pl-delete:{id}")),
        )
        .icon("surco/menu-delete.svg"),
    );
    // Spotify dims Download for a list with no tracks to save.
    let download = if downloaded {
        menu::Item::new(
            text("desktop-lib-remove-download"),
            command(format!("pl-download:{id}")),
        )
        .icon("surco/downloaded.svg")
    } else {
        menu::Item::new(
            text("desktop-lib-download"),
            command(format!("pl-download:{id}")),
        )
        .icon("surco/download-circle.svg")
    };
    actions.push(if list.tracks.is_empty() {
        download.disabled()
    } else {
        download
    });
    actions.push(
        menu::Item::new(
            text("desktop-lib-create-playlist-action"),
            command("create:playlist".into()),
        )
        .icon("surco/menu-create-playlist.svg")
        .separator_before(),
    );
    actions.push(
        menu::Item::new(
            text("desktop-lib-create-folder-action"),
            command("create:folder".into()),
        )
        .icon("surco/menu-plus.svg"),
    );
    actions.push(
        menu::Item::new(
            text(if list.private {
                "desktop-lib-make-public"
            } else {
                "desktop-lib-make-private"
            }),
            command(format!("pl-private:{id}")),
        )
        .icon(if list.private {
            "surco/menu-unlock.svg"
        } else {
            "surco/menu-lock.svg"
        })
        .separator_before(),
    );
    actions.push(
        menu::Item::new(
            text("desktop-lib-invite"),
            command(format!("pl-collab:{id}")),
        )
        .icon("surco/menu-invite.svg"),
    );
    actions.push(
        menu::Item::new(
            text(if list.excluded_from_taste {
                "desktop-lib-include-taste"
            } else {
                "desktop-lib-exclude-taste"
            }),
            command(format!("pl-exclude:{id}")),
        )
        .icon("surco/menu-exclude.svg"),
    );

    let mut moves = vec![menu::Item::new(
        text("desktop-lib-create-folder-action"),
        command(format!("pl-move-new:{id}")),
    )
    .icon("surco/menu-plus.svg")];
    if in_folder {
        moves.push(
            menu::Item::new(
                text("desktop-lib-remove-folder"),
                command(format!("pl-move:{id}:root")),
            )
            .icon("surco/menu-folder.svg"),
        );
    }
    moves.extend(state.collection.folders.iter().map(|folder| {
        menu::Item::new(
            folder.name.clone(),
            command(format!("pl-move:{id}:{}", folder.id)),
        )
        .icon("surco/menu-folder.svg")
        .searchable()
    }));
    actions.push(
        menu::Item::new(text("desktop-lib-move-folder"), noop())
            .icon("surco/menu-folder.svg")
            .submenu(moves)
            .search(text("desktop-lib-find-folder")),
    );

    let others = state
        .collection
        .playlists
        .iter()
        .filter(|other| other.id != id)
        .map(|other| {
            menu::Item::new(
                other.name.clone(),
                command(format!("pl-add-to:{id}:{}", other.id)),
            )
            .searchable()
        })
        .collect();
    actions.push(
        menu::Item::new(text("desktop-lib-add-other"), noop())
            .icon("surco/menu-plus.svg")
            .submenu(others)
            .search(text("desktop-lib-find-playlist")),
    );
    actions.push(
        menu::Item::new(
            text(if pinned {
                "desktop-lib-unpin"
            } else {
                "desktop-lib-pin"
            }),
            command(format!("pl-pin:{id}")),
        )
        .icon("surco/menu-pin.svg"),
    );
    actions.push(
        menu::Item::new(text("desktop-lib-share"), noop())
            .icon("surco/menu-share.svg")
            .submenu(vec![menu::Item::new(
                text("desktop-lib-copy-link"),
                command(format!("pl-share:{id}")),
            )
            .icon("icons/copy.svg")]),
    );
    actions
}

/// Drives the search field's width between its magnifier and its open field (200ms, ease-out).
#[derive(Default)]
struct SearchTween {
    searching: Cell<bool>,
    since: Cell<Option<Instant>>,
    blur: RefCell<Option<Subscription>>,
    // Set by the click that opens the field; the field's input is focused on the render that shows it.
    focus_pending: Cell<bool>,
}

/// A search that opens from its magnifier into a field, and shuts again when left empty.
pub(crate) struct SearchBar {
    /// The id of the magnifier, which opens and shuts the search.
    pub click: &'static str,
    /// The id of the field's input.
    pub input: &'static str,
    /// The keyed state of the open and shut animation.
    pub tween: &'static str,
    pub placeholder: &'static str,
    pub searching: bool,
    pub query: String,
    /// Whether the field is always open, as the wide library's is.
    pub wide: bool,
    /// How far the field travels out of the magnifier, in pixels.
    pub travel: f32,
    /// Whether the open field takes the row's free room (up to `travel`), so it ends where
    /// the next control begins.
    pub fill: bool,
    /// Whether the app's search is open, for the blur that shuts an empty one.
    pub open_now: fn(&State) -> bool,
}

pub(crate) fn search_bar(
    app: &mut SurcoApp,
    bar: SearchBar,
    window: &mut Window,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let SearchBar {
        click,
        input: input_id,
        tween: tween_key,
        placeholder,
        searching,
        query,
        wide,
        travel,
        fill,
        open_now,
    } = bar;
    let motion = app.bridge.state.motion;
    let input = app.text_input(input_id, &query, placeholder, window, cx);
    let tween = window
        .use_keyed_state(tween_key, cx, |_, _| Rc::new(SearchTween::default()))
        .read(cx)
        .clone();
    if tween.searching.get() != searching {
        tween.searching.set(searching);
        tween.since.set(Some(Instant::now()));
    }
    let focus = input.read(cx).focus_handle(cx);
    if searching && tween.focus_pending.replace(false) {
        focus.focus(window, cx);
    }
    if tween.blur.borrow().is_none() {
        let subscription = cx.on_focus_out(&focus, window, move |app, _, _, cx| {
            if open_now(&app.bridge.state) && app.input_value(input_id, cx).is_empty() {
                app.dispatch(UiAction::Clicked { id: click.into() }, cx);
            }
        });
        *tween.blur.borrow_mut() = Some(subscription);
    }
    let t = match tween.since.get() {
        Some(start) if motion => {
            (start.elapsed().as_secs_f32() / encore::MOTION_BASE.as_secs_f32()).min(1.)
        }
        _ => 1.,
    };
    if t < 1. {
        window.request_animation_frame();
    }
    let eased = 1. - (1. - t).powi(3);
    let open = match (wide, searching) {
        (true, _) => 1.,
        (false, true) => eased,
        (false, false) => 1. - eased,
    };

    let mut bar = div()
        .id(click)
        .group(click)
        .relative()
        .h(px(32.))
        .when(fill, |d| {
            d.flex_1().min_w(px(32.)).max_w(px(32. + travel * open))
        })
        .when(!fill, |d| d.w(px(32. + travel * open)).flex_shrink_0())
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(px(CONTROL_RADIUS));
    if searching || wide {
        bar = bar.bg(rgb(BG_HOVER));
    } else {
        let pending = tween.clone();
        bar = bar
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                pending.focus_pending.set(true);
                app.dispatch(UiAction::Clicked { id: click.into() }, cx);
            }));
    }
    bar = bar.child(div().pl(px(8.)).flex_shrink_0().child(glyph(
        "search",
        16.,
        if searching || wide {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        },
    )));
    if searching || wide || t < 1. {
        bar = bar.child(
            div()
                .flex_1()
                .min_w_0()
                .pl_2()
                .pr_2()
                .text_sm()
                .child(Input::new(&input).appearance(false)),
        );
    }
    bar
}

/// The sort trigger: the current sort's name (hidden while searching) and the current view's icon.
fn sort_view(
    sort: Sort,
    view: LibraryView,
    open: bool,
    label_shown: bool,
    cx: &mut Context<SurcoApp>,
) -> Div {
    let icon = match view {
        LibraryView::Compact => "view-compact-list",
        LibraryView::List => "sort",
        LibraryView::CompactGrid => "view-compact-grid",
        LibraryView::Grid => "view-grid",
    };
    let trigger = div()
        .id("library-sort")
        .group("library-sort")
        .h(px(32.))
        .flex()
        .items_center()
        .gap_2()
        .text_sm()
        .text_color(rgb(TEXT_SECONDARY))
        .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.dispatch(
                UiAction::Clicked {
                    id: "library-sort".into(),
                },
                cx,
            );
        }))
        .when(label_shown, |d| d.child(sort.label()))
        .child(
            glyph(icon, 16., TEXT_SECONDARY)
                .group_hover("library-sort", |s| s.text_color(rgb(TEXT_PRIMARY))),
        );
    if !open {
        return div().child(trigger);
    }
    let heading = |label| {
        div()
            .px_3()
            .pt_3()
            .pb_2()
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(TEXT_SECONDARY))
            .child(text(label))
    };
    let panel = menu::surface()
        .occlude()
        .min_w(px(204.))
        .p_1()
        .child(heading("desktop-sort-by"))
        .children(Sort::ALL.map(|value| {
            setting_row(
                format!("library-sort:{}", value.slug()),
                value.label(),
                value == sort,
                cx,
            )
        }))
        .child(div().my_1().h(px(1.)).bg(rgba(0xFFFFFF1A)))
        .child(heading("desktop-view-as"))
        .child(
            div()
                .flex()
                .p_1()
                .rounded(px(4.))
                .bg(rgba(0xFFFFFF0D))
                .children(LibraryView::ALL.map(|value| view_cell(value, value == view, cx))),
        );

    // The absolute wrapper includes the toggle in its click-away bounds; defer the
    // popover so it stays above the scrollable library content without shifting it.
    div().relative().h(px(32.)).w(px(160.)).child(
        div()
            .absolute()
            .top_0()
            .right_0()
            .flex()
            .flex_col()
            .items_end()
            .child(trigger)
            .on_mouse_down_out(cx.listener(|app, _, _, cx| {
                app.dispatch(
                    UiAction::Clicked {
                        id: "library-menu-close".into(),
                    },
                    cx,
                );
            }))
            .child(deferred(div().pt_1().child(panel))),
    )
}

fn setting_row(
    id: String,
    label: &'static str,
    selected: bool,
    cx: &mut Context<SurcoApp>,
) -> Stateful<Div> {
    let action = id.clone();
    let green = encore::TEXT_BRIGHT_ACCENT;
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .justify_between()
        .h(px(40.))
        .px_3()
        .gap_4()
        .rounded(px(2.))
        .text_base()
        .text_color(rgb(if selected { green } else { TEXT_PRIMARY }))
        .hover(|s| s.bg(rgba(0xFFFFFF1A)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx)
        }))
        .child(div().flex_1().child(label))
        .when(selected, |d| {
            d.child(glyph("check", 16., green).flex_shrink_0())
        })
}

/// One of the four view choices in the popover's row.
fn view_cell(value: LibraryView, selected: bool, cx: &mut Context<SurcoApp>) -> AnyElement {
    let action = format!("library-view:{}", value.slug());
    let tip_id = format!("tip:{action}");
    let icon = match value {
        LibraryView::Compact => "view-compact-list",
        LibraryView::List => "sort",
        LibraryView::CompactGrid => "view-compact-grid",
        LibraryView::Grid => "view-grid",
    };
    let cell_trigger = div()
        .id(SharedString::from(action.clone()))
        .flex_1()
        .h(px(40.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .when(selected, |d| d.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.dispatch(UiAction::Clicked { id: action.clone() }, cx)
        }))
        .child(glyph(
            icon,
            16.,
            if selected {
                encore::TEXT_BRIGHT_ACCENT
            } else {
                TEXT_SECONDARY
            },
        ));
    if crate::ui::mobile_layout() {
        return cell_trigger.into_any_element();
    }
    crate::icons::hover_tip(cell_trigger, tip_id, value.label(), Placement::Top)
        // The popover row lays cells out with flex_1; the card's trigger wrapper must take that share.
        .trigger_style(StyleRefinement::default().flex_1())
        .into_any_element()
}

/// How a library item is drawn: a row, or a tile in one of the grids.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Row,
    CompactTile,
    Tile,
    WideTile,
}

fn expanded_row(
    item: Item,
    thumb: Option<Div>,
    shape: Shape,
    // The drag and the folder the row is in, `None` at the root.
    drag: Option<(Rc<RefCell<LibraryDrag>>, Option<u64>)>,
    cx: &mut Context<SurcoApp>,
) -> impl IntoElement {
    // Pinned rows stay where they are: they neither drag nor take a drop.
    let movable = drag.filter(|_| !item.pinned);
    let lifted = movable
        .as_ref()
        .is_some_and(|(drag, _)| drag.borrow().lifts(&item.key));
    let track = movable.clone().map(|(drag, lane)| {
        row_bounds(
            item.key.clone(),
            item.title.clone(),
            shape != Shape::Row,
            lane,
            false,
            drag,
        )
    });
    // Compact rows and compact tiles have no subtitle, so their pin sits beside the title.
    let tile = shape != Shape::Row;
    let subtitled = thumb.is_some() && shape != Shape::CompactTile;
    let active = item.active;
    let title = div()
        .min_w_0()
        .flex()
        .items_center()
        .gap_1()
        .when(!subtitled && item.pinned, |d| d.child(pin_indicator()))
        .child(
            div()
                .min_w_0()
                .text_color(rgb(TEXT_PRIMARY))
                .truncate()
                .when(shape == Shape::CompactTile, |d| d.text_sm())
                .when(shape != Shape::CompactTile, |d| d.text_base())
                .child(item.title.clone()),
        );
    let label = div()
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(title)
        .when(subtitled, |d| {
            d.child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_sm()
                    .text_color(rgb(TEXT_SECONDARY))
                    .when(item.pinned, |d| d.child(pin_indicator()))
                    .child(div().min_w_0().truncate().child(item.subtitle.clone())),
            )
        });
    let row = div()
        .id(SharedString::from(item.key.clone()))
        .flex()
        .min_w_0()
        .rounded(px(6.))
        .when(tile, |d| {
            d.flex_1()
                .flex_col()
                .items_center()
                .gap_1p5()
                .p_1p5()
                .rounded(px(CONTROL_RADIUS))
        })
        .when(shape == Shape::WideTile, |d| d.flex_none().w(px(162.)))
        .when(!tile, |d| {
            d.w_full().items_center().gap_3().p_2().min_h(px(64.))
        })
        .when(active, |d| d.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
        .hover(move |s| {
            s.bg(rgba(if active {
                encore::BACKGROUND_TINTED_HIGHLIGHT
            } else {
                encore::BACKGROUND_TINTED_BASE
            }))
        })
        .cursor_pointer()
        .when(lifted, |d| d.opacity(0.4))
        .when(movable.is_some(), |d| d.relative())
        .children(thumb)
        .child(label.when(tile, |d| d.w_full()))
        .children(track);
    interactive(row, item, false, movable.map(|(drag, _)| drag), cx)
}

/// The rows of a drag as they were painted: the list's rows and the folder rows, each with its
/// key, its bounds and the part of them the scroll area shows.
#[derive(Default)]
struct LibraryDrag {
    /// Whether a row may start a drag now: not while a phone's search field has the keyboard.
    enabled: bool,
    rows: Vec<LibraryRow>,
    /// The part of the scroll area the list shows, and where its content starts, as last painted.
    area: Bounds<Pixels>,
    origin: Point<Pixels>,
    /// The index in `rows` of the row pressed, while the press lasts.
    press: Option<usize>,
    start: Point<Pixels>,
    pointer: Point<Pixels>,
    dragging: bool,
    /// Whether the press moved on, so its release is not also a click or a menu.
    moved: bool,
    /// Whether the press is a phone's long press, which claims the touch.
    touch: bool,
}

struct LibraryRow {
    key: String,
    title: String,
    /// Whether the row is a grid cell rather than a line of a list.
    tile: bool,
    /// The folder the row is in, `None` at the root. A folder's own row carries its folder.
    lane: Option<u64>,
    /// A folder's own row: a drop target for root playlists, never dragged.
    header: bool,
    bounds: Bounds<Pixels>,
    visible: Bounds<Pixels>,
}

/// Where a drag lets go: before or after a row of a lane, or into a folder.
#[derive(Clone, Debug, PartialEq)]
enum Drop {
    Reorder {
        key: String,
        after: bool,
        lane: Option<u64>,
    },
    Into(u64),
}

/// A drag that let go on a drop: the row dragged, the lane it came from and where it went.
struct Move {
    key: String,
    from: Option<u64>,
    drop: Drop,
}

/// Past this many pixels a press is a drag, not a click.
const DRAG_SLOP: f32 = 4.;
/// Within this many pixels of the top or bottom of the list, a drag scrolls it, by up to
/// `AUTO_SCROLL_STEP` a frame.
const AUTO_SCROLL_ZONE: f32 = 48.;
const AUTO_SCROLL_STEP: f32 = 14.;

fn beyond_slop(from: Point<Pixels>, to: Point<Pixels>) -> bool {
    let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
    dx * dx + dy * dy > DRAG_SLOP * DRAG_SLOP
}

fn distance(a: Point<Pixels>, b: Point<Pixels>) -> f32 {
    let (dx, dy) = (f32::from(a.x - b.x), f32::from(a.y - b.y));
    dx * dx + dy * dy
}

/// How far a drag scrolls the list this frame, in pixels of content moved down: up near the top,
/// down near the bottom, and nothing in between.
fn auto_scroll(pointer: f32, top: f32, bottom: f32) -> f32 {
    let up = (top + AUTO_SCROLL_ZONE - pointer) / AUTO_SCROLL_ZONE;
    let down = (pointer - (bottom - AUTO_SCROLL_ZONE)) / AUTO_SCROLL_ZONE;
    if up > 0. {
        AUTO_SCROLL_STEP * up.min(1.)
    } else if down > 0. {
        -AUTO_SCROLL_STEP * down.min(1.)
    } else {
        0.
    }
}

/// The order after `dragged` is put before (or after) `target`, the other rows keeping their
/// places. Without a target it goes last.
fn reorder<T: Clone + PartialEq>(full: &[T], dragged: &T, target: Option<(T, bool)>) -> Vec<T> {
    let mut keys: Vec<T> = full.iter().filter(|key| *key != dragged).cloned().collect();
    let at = target.map_or(keys.len(), |(target, after)| {
        keys.iter()
            .position(|key| *key == target)
            .map_or(keys.len(), |index| index + usize::from(after))
    });
    keys.insert(at, dragged.clone());
    keys
}

impl LibraryDrag {
    fn lifts(&self, key: &str) -> bool {
        self.dragging
            && self
                .press
                .and_then(|index| self.rows.get(index))
                .is_some_and(|row| row.key == key)
    }

    /// Where the dragged row would land: the drop, the mark that shows it, and whether the mark
    /// outlines a folder rather than drawing a line or an edge.
    fn target(&self) -> Option<(Drop, Bounds<Pixels>, bool)> {
        let from = self.rows.get(self.press?)?;
        let pointer = self.pointer;
        if from.lane.is_none() && from.key.starts_with("playlist:") {
            let header = self
                .rows
                .iter()
                .find(|row| row.header && row.visible.contains(&pointer));
            if let Some(header) = header {
                let top = f32::from(header.bounds.top());
                let height = f32::from(header.bounds.size.height);
                let y = f32::from(pointer.y);
                if let (Some(folder), true) = (
                    header.lane,
                    y >= top + height / 4. && y <= top + height * 3. / 4.,
                ) {
                    return Some((Drop::Into(folder), header.bounds, true));
                }
            }
        }
        // Out of a folder, the root rows are the targets once the pointer is down among them.
        let root_top = self
            .rows
            .iter()
            .filter(|row| !row.header && row.lane.is_none())
            .map(|row| f32::from(row.bounds.top()))
            .reduce(f32::min);
        let to_root = from.lane.is_none()
            || root_top.is_some_and(|top| f32::from(pointer.y) >= top);
        let lane = if to_root { None } else { from.lane };
        let cands: Vec<&LibraryRow> = self
            .rows
            .iter()
            .filter(|row| !row.header && row.key != from.key && row.lane == lane)
            .collect();
        if cands.first()?.tile {
            let nearest = cands.iter().min_by(|a, b| {
                let near = |row: &&&LibraryRow| distance(row.bounds.center(), pointer);
                near(a).total_cmp(&near(b))
            })?;
            let cell = nearest.bounds;
            let after = pointer.x > cell.center().x;
            let x = if after { cell.right() - px(2.) } else { cell.left() };
            let mark = Bounds::new(point(x, cell.top()), size(px(2.), cell.size.height));
            let drop = Drop::Reorder {
                key: nearest.key.clone(),
                after,
                lane,
            };
            return Some((drop, mark, false));
        }
        // A list: before the first row whose middle is below the pointer, else after the last.
        let (row, after) = match cands
            .iter()
            .find(|row| f32::from(row.bounds.center().y) > f32::from(pointer.y))
        {
            Some(row) => (*row, false),
            None => (*cands.last()?, true),
        };
        let y = if after {
            row.bounds.bottom()
        } else {
            row.bounds.top()
        };
        let mark = Bounds::new(
            point(row.bounds.left(), y - px(1.)),
            size(row.bounds.size.width, px(2.)),
        );
        let drop = Drop::Reorder {
            key: row.key.clone(),
            after,
            lane,
        };
        Some((drop, mark, false))
    }

    /// The drag as it lets go, if it lets go on a drop.
    fn release(&self) -> Option<Move> {
        if !self.dragging {
            return None;
        }
        let from = self.rows.get(self.press?)?;
        let (drop, _, _) = self.target()?;
        Some(Move {
            key: from.key.clone(),
            from: from.lane,
            drop,
        })
    }
}

/// A row that can be dragged, or a folder row that takes a drop, records its bounds as it paints.
fn row_bounds(
    key: String,
    title: String,
    tile: bool,
    lane: Option<u64>,
    header: bool,
    drag: Rc<RefCell<LibraryDrag>>,
) -> impl IntoElement {
    canvas(
        |bounds, _, _| bounds,
        move |_, bounds, window, _| {
            let visible = bounds.intersect(&window.content_mask().bounds);
            drag.borrow_mut().rows.push(LibraryRow {
                key,
                title,
                tile,
                lane,
                header,
                bounds,
                visible,
            });
        },
    )
    .absolute()
    .inset_0()
}

/// The engine clicks that carry out a drop, in order.
fn drop_clicks(state: &State, moved: &Move) -> Vec<String> {
    let playlist = |key: &str| {
        key.strip_prefix("playlist:")
            .and_then(|id| id.parse::<u64>().ok())
    };
    let root_order = |dragged: &str, target: Option<(String, bool)>| {
        let mut full: Vec<String> = items(state, true)
            .into_iter()
            .filter(|item| !item.pinned)
            .map(|item| item.key)
            .collect();
        // The rail puts Liked first; the list, after the playlists. Never placed yet, it stays
        // where the list shows it.
        if !state.collection.order.iter().any(|key| key == "liked") {
            if let Some(at) = full.iter().position(|key| key == "liked") {
                let liked = full.remove(at);
                let after = full.iter().rposition(|key| key.starts_with("playlist:") || key == "downloads");
                full.insert(after.map_or(0, |at| at + 1), liked);
            }
        }
        let order = reorder(&full, &dragged.to_owned(), target);
        format!("library-order:{}", order.join(","))
    };
    match (&moved.drop, moved.from) {
        (Drop::Into(folder), _) => playlist(&moved.key)
            .map(|id| format!("pl-move:{id}:{folder}"))
            .into_iter()
            .collect(),
        (Drop::Reorder { key, after, lane: None }, None) => {
            vec![root_order(&moved.key, Some((key.clone(), *after)))]
        }
        (Drop::Reorder { key, after, lane: None }, Some(_)) => {
            let Some(id) = playlist(&moved.key) else {
                return Vec::new();
            };
            vec![
                format!("pl-move:{id}:root"),
                root_order(&moved.key, Some((key.clone(), *after))),
            ]
        }
        (Drop::Reorder { key, after, lane: Some(folder) }, Some(from)) if from == *folder => {
            let Some(held) = state.collection.folders.iter().find(|held| held.id == *folder) else {
                return Vec::new();
            };
            let (Some(dragged), Some(target)) = (playlist(&moved.key), playlist(key)) else {
                return Vec::new();
            };
            let ids = reorder(&held.playlists, &dragged, Some((target, *after)));
            let ids: Vec<String> = ids.iter().map(u64::to_string).collect();
            vec![format!("folder-order:{folder}:{}", ids.join(","))]
        }
        _ => Vec::new(),
    }
}

/// Lets a drag go where the pointer is: the moves it asks for, or none when it lets go outside
/// the list. The press ends either way.
fn finish(
    drag: &Rc<RefCell<LibraryDrag>>,
    at: Point<Pixels>,
    app: &WeakEntity<SurcoApp>,
    window: &mut Window,
    cx: &mut App,
) {
    let moved = {
        let mut state = drag.borrow_mut();
        state.pointer = at;
        let moved = if state.area.contains(&at) {
            state.release()
        } else {
            None
        };
        state.press = None;
        state.dragging = false;
        state.touch = false;
        moved
    };
    redraw(app, window, cx);
    if let Some(moved) = moved {
        let _ = app.update(cx, |app, cx| {
            for id in drop_clicks(&app.bridge.state, &moved) {
                app.dispatch(UiAction::Clicked { id }, cx);
            }
        });
    }
}

fn redraw(app: &WeakEntity<SurcoApp>, window: &mut Window, cx: &mut App) {
    window.refresh();
    let _ = app.update(cx, |_, cx| cx.notify());
}

/// The pill that follows the pointer while a row is dragged, with the row's title.
fn drag_ghost(drag: &Rc<RefCell<LibraryDrag>>) -> Option<Div> {
    let state = drag.borrow();
    if !state.dragging {
        return None;
    }
    let title = state
        .press
        .and_then(|index| state.rows.get(index))
        .map(|row| row.title.clone())?;
    let x = f32::from(state.pointer.x - state.origin.x) + 12.;
    let y = f32::from(state.pointer.y - state.origin.y) + 12.;
    Some(
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .max_w(px(220.))
            .px_3()
            .py_1p5()
            .rounded_full()
            .bg(rgb(encore::CONTEXT_MENU_BG))
            .text_size(px(13.))
            .text_color(rgb(TEXT_PRIMARY))
            .truncate()
            .child(title),
    )
}

/// Listens for the drag over the whole list, scrolls it near its edges, and paints the mark of
/// where the row would land. It paints last, after the rows have recorded themselves. Its
/// listeners are the window's, so a press anywhere on the list is seen.
fn drag_overlay(
    drag: Rc<RefCell<LibraryDrag>>,
    scroll: ScrollHandle,
    app: WeakEntity<SurcoApp>,
) -> impl IntoElement {
    let dragging = drag.borrow().dragging;
    let reset = drag.clone();
    let viewport = scroll.clone();
    canvas(
        move |bounds, _, _| {
            let mut state = reset.borrow_mut();
            state.rows.clear();
            state.origin = bounds.origin;
            state.area = viewport.bounds();
        },
        move |_, _, window, _| {
            let presses = drag.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, _, _| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let mut state = presses.borrow_mut();
                state.moved = false;
                state.dragging = false;
                state.touch = false;
                let found = state
                    .rows
                    .iter()
                    .position(|row| !row.header && row.visible.contains(&event.position));
                state.press = (event.button == MouseButton::Left && state.enabled)
                    .then_some(found)
                    .flatten();
                state.start = event.position;
                state.pointer = event.position;
            });

            let moves = drag.clone();
            let move_app = app.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let mut state = moves.borrow_mut();
                if state.press.is_none() {
                    return;
                }
                if !event.dragging() {
                    // The release came where no listener saw it.
                    state.press = None;
                    state.dragging = false;
                    drop(state);
                    redraw(&move_app, window, cx);
                    return;
                }
                state.pointer = event.position;
                let started = !state.dragging && beyond_slop(state.start, event.position);
                if started {
                    state.dragging = true;
                    state.moved = true;
                }
                drop(state);
                if started {
                    // The search field gives up the keyboard to the drag.
                    let _ = move_app.update(cx, |app, cx| app.root_focus.focus(window, cx));
                }
                redraw(&move_app, window, cx);
            });

            let releases = drag.clone();
            let release_app = app.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                    return;
                }
                let dragging = releases.borrow().dragging;
                if dragging {
                    finish(&releases, event.position, &release_app, window, cx);
                } else {
                    releases.borrow_mut().press = None;
                }
            });

            // A phone's long press claims the touch: the list stops scrolling under the finger,
            // and the moves that follow are the drag.
            let touches = drag.clone();
            let touch_app = app.clone();
            window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                match event.phase {
                    TouchPhase::Started => {
                        let mut state = touches.borrow_mut();
                        if !state.enabled {
                            return;
                        }
                        let found = state.rows.iter().position(|row| {
                            !row.header && row.visible.contains(&event.start_position)
                        });
                        let Some(index) = found else {
                            return;
                        };
                        window.prevent_default();
                        state.press = Some(index);
                        state.start = event.start_position;
                        state.pointer = event.start_position;
                        state.dragging = false;
                        state.moved = false;
                        state.touch = true;
                    }
                    TouchPhase::Moved => {
                        let mut state = touches.borrow_mut();
                        if !state.touch || state.press.is_none() {
                            return;
                        }
                        state.pointer = event.position;
                        let started = !state.dragging && beyond_slop(state.start, event.position);
                        if started {
                            state.dragging = true;
                            state.moved = true;
                        }
                        drop(state);
                        if started {
                            let _ = touch_app.update(cx, |app, cx| {
                                app.root_focus.focus(window, cx)
                            });
                        }
                        redraw(&touch_app, window, cx);
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        if touches.borrow().touch {
                            finish(&touches, event.position, &touch_app, window, cx);
                        }
                    }
                }
            });

            // While a drag runs, the list takes no wheel or pan scrolling.
            let scrolls = drag.clone();
            window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && scrolls.borrow().dragging {
                    cx.stop_propagation();
                }
            });

            // Escape cancels a drag: the release that follows drops nothing.
            let cancels = drag.clone();
            let cancel_app = app.clone();
            window.on_key_event(move |event: &KeyDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.keystroke.key != "escape" {
                    return;
                }
                let dragging = cancels.borrow().dragging;
                if dragging {
                    let mut state = cancels.borrow_mut();
                    state.press = None;
                    state.dragging = false;
                    state.touch = false;
                    drop(state);
                    redraw(&cancel_app, window, cx);
                }
            });

            let (pointer, area) = {
                let state = drag.borrow();
                (state.pointer, state.area)
            };
            if dragging {
                let delta = auto_scroll(
                    f32::from(pointer.y),
                    f32::from(area.top()),
                    f32::from(area.bottom()),
                );
                if delta != 0. {
                    let offset = scroll.offset();
                    let max = f32::from(scroll.max_offset().y);
                    let y = (f32::from(offset.y) + delta).clamp(-max, 0.);
                    scroll.set_offset(point(offset.x, px(y)));
                    // The drag keeps scrolling while the pointer stays in the zone.
                    window.request_animation_frame();
                }
            }
            let mark = drag.borrow().target();
            if let Some((_, bounds, folder)) = mark {
                if folder {
                    window.paint_quad(quad(
                        bounds,
                        px(6.),
                        rgba(0x00000000),
                        px(2.),
                        rgb(ACCENT),
                        BorderStyle::Solid,
                    ));
                } else {
                    window.paint_quad(fill(bounds, rgb(ACCENT)));
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .when(dragging, |d| d.cursor(CursorStyle::ClosedHand))
}

fn pin_indicator() -> Div {
    let green = rgb(encore::TEXT_BRIGHT_ACCENT);
    div()
        .w(px(12.))
        .h(px(14.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(div().w(px(7.)).h(px(2.)).rounded(px(1.)).bg(green))
        .child(div().w(px(4.)).h(px(4.)).bg(green))
        .child(div().w(px(10.)).h(px(2.)).rounded(px(1.)).bg(green))
        .child(div().w(px(2.)).h(px(4.)).rounded_b(px(1.)).bg(green))
}

fn thumbnail(app: &mut SurcoApp, item: &Item, size: f32) -> Div {
    let art = app.cover(item.artwork.as_deref());
    if let (None, Some(icon)) = (&art, item.icon) {
        return icon_tile(icon, size);
    }
    // GPUI does not clip children to rounded corners, so the image carries the radius too.
    let radius = if item.artist {
        size / 2.
    } else {
        CONTROL_RADIUS
    };
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(rgb(BG_ELEVATED))
        .children(art.map(|image| {
            img(image)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(px(radius))
        }))
}

fn icon_tile(icon: &'static str, size: f32) -> Div {
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(CONTROL_RADIUS))
        .when(icon == "heart-fill", |d| {
            d.bg(linear_gradient(
                135.0,
                linear_color_stop(rgb(0x450AF5), 0.0),
                linear_color_stop(rgb(0x8E8EE5), 1.0),
            ))
        })
        .when(icon == "download", |d| d.bg(rgb(0x163827)))
        .when(icon == "music", |d| d.bg(rgb(BG_CONTROL)))
        .flex()
        .items_center()
        .justify_center()
        .child(glyph(
            icon,
            size * 0.375,
            if icon == "download" {
                crate::theme::ACCENT
            } else {
                TEXT_PRIMARY
            },
        ))
}

fn rail_item(item: Item, thumb: Div, cx: &mut Context<SurcoApp>) -> impl IntoElement {
    let title: SharedString = item.title.clone().into();
    let subtitle: SharedString = item.subtitle.clone().into();
    let row = div()
        .id(SharedString::from(item.key.clone()))
        .relative()
        .p_2()
        .flex_shrink_0()
        .rounded(px(CONTROL_RADIUS))
        .when(item.active, |d| d.bg(rgba(encore::BACKGROUND_TINTED_BASE)))
        .hover(|s| s.bg(rgba(encore::BACKGROUND_TINTED_HIGHLIGHT)))
        .cursor_pointer()
        .tooltip(move |_, cx| {
            cx.new(|_| RailTip {
                title: title.clone(),
                subtitle: subtitle.clone(),
            })
            .into()
        })
        .child(thumb)
        .when(item.pinned, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom_1()
                    .right_1()
                    .p_0p5()
                    .rounded_full()
                    .bg(rgb(BG_ELEVATED))
                    .child(pin_indicator()),
            )
        });
    interactive(row, item, true, None, cx)
}

struct RailTip {
    title: SharedString,
    subtitle: SharedString,
}

impl Render for RailTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tooltip_surface()
            .max_w(px(260.))
            .px_3()
            .py_2()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(TEXT_PRIMARY))
                    .truncate()
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(TEXT_SECONDARY))
                    .truncate()
                    .child(self.subtitle.clone()),
            )
    }
}

fn interactive(
    row: Stateful<Div>,
    item: Item,
    rail: bool,
    drag: Option<Rc<RefCell<LibraryDrag>>>,
    cx: &Context<SurcoApp>,
) -> Stateful<Div> {
    let key = item.key;
    let open = item.open;
    row.on_click(cx.listener(move |app, _, _, cx| {
        // A drag that moved is not a click on the row it began on.
        if drag.as_ref().is_some_and(|drag| drag.borrow().moved) {
            return;
        }
        app.dispatch(UiAction::Clicked { id: open.clone() }, cx);
    }))
    .on_aux_click(cx.listener(move |app, event: &ClickEvent, window, cx| {
        if !event.is_right_click() && !matches!(event, ClickEvent::Touch(tap) if tap.long_press) {
            return;
        }
        let options = match key
            .strip_prefix("playlist:")
            .and_then(|id| id.parse::<u64>().ok())
        {
            Some(id) => playlist_menu(&app.bridge.state, id),
            None => {
                let Some(item) = items(&app.bridge.state, rail)
                    .into_iter()
                    .find(|item| item.key == key)
                else {
                    return;
                };
                item.menu()
                    .into_iter()
                    .map(|(_, label)| {
                        let key = key.clone();
                        menu::Item::new(text(label), move |app, cx| {
                            run_item_action(app, &key, rail, label, cx)
                        })
                    })
                    .collect()
            }
        };
        cx.stop_propagation();
        menu::open_context(
            app,
            key.clone().into(),
            event.position(),
            options,
            window,
            cx,
        );
    }))
}

fn run_item_action(
    app: &mut SurcoApp,
    key: &str,
    rail: bool,
    label: &str,
    cx: &mut Context<SurcoApp>,
) {
    // Resolve indices and the toggle label against current state, not an open popup's snapshot.
    let action = items(&app.bridge.state, rail)
        .into_iter()
        .find(|item| item.key == key)
        .and_then(|item| {
            item.menu()
                .into_iter()
                .find(|(_, current)| *current == label)
        });
    if let Some((id, _)) = action {
        app.dispatch(UiAction::Clicked { id }, cx);
    }
}

fn playlist_subtitle(count: usize) -> String {
    format!("{} • {}", text("common-playlist"), songs_count(count))
}

fn entry_subtitle(entry: &Entry) -> String {
    match entry {
        Entry::Artist(_) => text("common-artist").to_owned(),
        Entry::Album(album) => match &album.artist {
            Some(artist) => format!("{} • {artist}", text("common-album")),
            None => text("common-album").to_owned(),
        },
    }
}

fn kept_row_active(entry: &Entry, page: &Page) -> bool {
    match (entry, page) {
        (Entry::Artist(kept), Page::Artist(open)) => kept.id == open.id,
        (Entry::Album(kept), Page::Album(open)) => kept.id == open.id,
        _ => false,
    }
}

fn songs_count(count: usize) -> String {
    match i18n::current() {
        i18n::Language::Spanish => {
            if count == 1 {
                "1 canción".to_owned()
            } else {
                format!("{count} canciones")
            }
        }
        i18n::Language::English => {
            if count == 1 {
                "1 song".to_owned()
            } else {
                format!("{count} songs")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{kept_row_active, Entry, Page};
    use surco_core::{Album, AlbumRef, Artist, ArtistRef};

    use super::model::{items, layout, Item};
    use surco_core::Track;
    use surco_engine::{
        backend::{Command, Content, Event, Target},
        state::{LibraryView, Playlist, Sort, State},
        UiAction,
    };

    fn library() -> State {
        let mut state = State::default();
        state.collection.playlists = vec![Playlist {
            id: 42,
            name: "Zebra".into(),
            collaborative: false,
            picture: None,
            description: String::new(),
            mixed: false,
            on_profile: true,
            private: false,
            excluded_from_taste: false,
            tracks: vec![],
            added: Vec::new(),
        }];
        state.collection.kept = vec![
            Entry::Artist(ArtistRef {
                id: "same".into(),
                name: "mira".into(),
                subscribers: None,
                artwork_url: None,
            }),
            Entry::Album(AlbumRef {
                id: "same".into(),
                title: "alpha".into(),
                artist: Some("Zoe".into()),
                year: String::new(),
                artwork_url: None,
            }),
        ];
        state
    }

    fn click(state: &mut State, id: &str) -> Vec<Command> {
        state.update(&UiAction::Clicked { id: id.into() })
    }

    fn keys(state: &State, rail: bool) -> Vec<String> {
        items(state, rail).into_iter().map(|row| row.key).collect()
    }

    #[test]
    fn pins_use_stable_keys_and_keep_pin_order_in_both_layouts() {
        let mut state = library();
        let actions = [
            "pin:album:same",
            "pin:playlist:42",
            "pin:artist:same",
            "pin:downloads",
            "pin:liked",
        ];
        for action in actions {
            assert!(
                items(&state, false)
                    .iter()
                    .any(|row| { row.menu().contains(&(action.into(), "native-pin")) }),
                "missing {action}"
            );
            assert!(click(&mut state, action).is_empty());
        }
        let order = [
            "album:same",
            "playlist:42",
            "artist:same",
            "downloads",
            "liked",
        ];
        for rail in [false, true] {
            assert_eq!(keys(&state, rail), order);
        }
        let first = items(&state, false).remove(0);
        assert!(first.pinned);
        assert!(first
            .menu()
            .contains(&("pin:album:same".into(), "native-unpin")));
        click(&mut state, "pin:album:same");
        assert_eq!(
            keys(&state, false),
            [
                "playlist:42",
                "artist:same",
                "downloads",
                "liked",
                "album:same"
            ]
        );
    }

    #[test]
    fn sorting_uses_case_insensitive_titles_and_album_creators_without_changing_open_ids() {
        let mut state = library();
        click(&mut state, "pin:artist:same");
        let kept = |state: &State| {
            items(state, false)
                .into_iter()
                .filter(|row| row.key.contains(':'))
                .map(|row| (row.key, row.open))
                .collect::<Vec<_>>()
        };
        let expected = |second, third| vec![("artist:same".into(), "kept:0".into()), second, third];
        let list = || ("playlist:42".into(), "playlist:0".into());
        let album = || ("album:same".into(), "kept:1".into());
        assert_eq!(kept(&state), expected(list(), album()));
        click(&mut state, "library-sort:alphabetical");
        assert_eq!(kept(&state), expected(album(), list()));
        click(&mut state, "library-sort:creator");
        assert_eq!(kept(&state), expected(list(), album()));
        assert_eq!(state.settings.library_sort, Sort::Creator);
    }

    #[test]
    fn view_actions_select_distinct_layouts_and_close_popover() {
        let mut state = library();
        for (action, view, art, columns) in [
            ("library-view:compact", LibraryView::Compact, 0., 1),
            ("library-view:list", LibraryView::List, 48., 1),
            ("library-view:grid", LibraryView::Grid, 96., 2),
        ] {
            click(&mut state, "library-sort");
            assert!(state.library_menu);
            click(&mut state, action);
            assert!(!state.library_menu);
            assert_eq!(state.settings.library_view, view);
            assert_eq!(layout(state.settings.library_view), (art, columns));
        }
        click(&mut state, "library-sort");
        click(&mut state, "library-menu-close");
        assert!(!state.library_menu);
    }

    #[test]
    fn menu_only_offers_play_for_actions_that_play_the_selected_item() {
        let mut state = library();
        let song = Track {
            id: "song".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            artist_id: None,
            album: None,
            album_id: None,
            artwork_url: None,
            duration_ms: 0,
            explicit: false,
        };
        state.collection.liked.push(song.clone());
        state.collection.playlists[0].tracks.push(song.clone());
        state.saved.push(song.clone());
        let row = |state: &State, key: &str| -> Item {
            items(state, false)
                .into_iter()
                .find(|row| row.key == key)
                .unwrap()
        };
        for (key, open) in [
            ("liked", "liked"),
            ("downloads", "downloads"),
            ("playlist:42", "playlist:0"),
        ] {
            assert_eq!(
                row(&state, key).menu(),
                [
                    (open.into(), "native-open"),
                    (format!("pin:{key}"), "native-pin")
                ]
            );
            click(&mut state, open);
            assert_eq!(
                row(&state, key).menu()[1],
                ("page-play".into(), "common-play")
            );
            assert_eq!(
                click(&mut state, "page-play"),
                [Command::PlayList {
                    tracks: vec![song.clone()],
                    index: 0
                }]
            );
            state.page = Page::Search;
        }
        state.collection.liked.clear();
        state.page = Page::Liked;
        assert!(!row(&state, "liked")
            .menu()
            .iter()
            .any(|(_, label)| *label == "common-play"));
        for (key, index) in [("artist:same", 0), ("album:same", 1)] {
            assert_eq!(
                row(&state, key).menu()[1],
                (format!("tile-play:kept:{index}"), "common-play")
            );
        }
        let target = Target::Album("same".into());
        let action = row(&state, "album:same").menu()[1].0.clone();
        assert_eq!(click(&mut state, &action), [Command::Open(target.clone())]);
        assert_eq!(state.page, Page::Liked);
        assert_eq!(
            state.apply(Event::Opened {
                target,
                result: Ok(Content::Album(Album {
                    id: "same".into(),
                    title: "Alpha".into(),
                    artist: "Zoe".into(),
                    artist_id: None,
                    year: String::new(),
                    artwork_url: None,
                    tracks: vec![song.clone()],
                })),
            }),
            [Command::PlayList {
                tracks: vec![song],
                index: 0
            }]
        );
    }

    #[test]
    fn kept_rows_highlight_by_catalog_kind_and_id() {
        let artist = Entry::Artist(ArtistRef {
            id: "shared-id".into(),
            name: "Library name".into(),
            subscribers: None,
            artwork_url: None,
        });
        let album = Entry::Album(AlbumRef {
            id: "shared-id".into(),
            title: "Library name".into(),
            artist: None,
            year: String::new(),
            artwork_url: None,
        });
        let artist_page = |id: &str| {
            Page::Artist(Artist {
                id: id.into(),
                name: "Catalog name".into(),
                subscribers: None,
                artwork_url: None,
                songs: vec![],
                albums: vec![],
                singles: vec![],
                videos: Vec::new(),
                related: Vec::new(),
            })
        };
        let album_page = |id: &str| {
            Page::Album(Album {
                id: id.into(),
                title: "Catalog name".into(),
                artist: String::new(),
                artist_id: None,
                year: String::new(),
                artwork_url: None,
                tracks: vec![],
            })
        };

        assert!(kept_row_active(&artist, &artist_page("shared-id")));
        assert!(kept_row_active(&album, &album_page("shared-id")));
        assert!(!kept_row_active(&artist, &album_page("shared-id")));
        assert!(!kept_row_active(&album, &artist_page("shared-id")));
        assert!(!kept_row_active(&artist, &artist_page("another-id")));
        assert!(!kept_row_active(&album, &album_page("another-id")));
        assert!(!kept_row_active(&artist, &Page::Liked));
        assert!(!kept_row_active(&album, &Page::Liked));
    }

    #[test]
    fn a_drop_while_searching_keeps_the_hidden_rows_in_their_places() {
        let full = ["a", "b", "c", "d", "e"].map(str::to_owned).to_vec();
        let s = |key: &str| key.to_owned();
        // "b" and "d" are hidden by the search, "a", "c" and "e" show.
        assert_eq!(
            super::reorder(&full, &s("e"), Some((s("c"), false))),
            ["a", "b", "e", "c", "d"]
        );
        assert_eq!(
            super::reorder(&full, &s("a"), Some((s("e"), true))),
            ["b", "c", "d", "e", "a"],
            "after the last visible row"
        );
        assert_eq!(
            super::reorder(&full, &s("a"), None),
            ["b", "c", "d", "e", "a"],
            "no target goes last"
        );
    }
}
